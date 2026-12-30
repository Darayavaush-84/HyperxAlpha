//! Linux transport. Enumeration is restricted to the known hidraw interface.
//! No USB driver detach, audio device, serial port, privilege change or raw CLI.
use crate::{
    protocol::LEN,
    session::{Session, Transport},
    state::{Cable, Snapshot, Status},
};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{OFlags, major, minor},
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::{
        fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
        io::{AsFd, BorrowedFd},
    },
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

const SYS: &str = "/sys/class/hidraw";
const RECEIVER: &str = "HID_ID=0003:000003F0:0000098D";

fn descriptor_ok(bytes: &[u8], data_len: u8) -> bool {
    bytes.starts_with(&[
        6, 0x43, 0xff, 10, 2, 2, 0xa1, 1, 0x85, 0x21, 0x95, data_len, 0x75, 8, 0x15, 0, 0x26, 0xff,
        0, 9, 0, 0x81, 2, 9, 0, 0x91, 2, 0xc0,
    ])
}

fn read_text(path: impl AsRef<Path>) -> Option<String> {
    Some(fs::read_to_string(path).ok()?.trim().to_owned())
}

fn revision(raw: &str) -> Option<String> {
    let v = raw.as_bytes();
    if v.len() != 4 || !v.iter().all(u8::is_ascii_digit) || raw == "0000" {
        return None;
    }
    Some(format!(
        "{}.{}.{}.{}",
        v[0] as char, v[1] as char, v[2] as char, v[3] as char
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Identity {
    sys: PathBuf,
    path: PathBuf,
    instance: PathBuf,
    dev: String,
}

fn identify(h: &Path) -> Option<Identity> {
    let name = h.file_name()?.to_str()?;
    let suffix = name.strip_prefix("hidraw")?;
    if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let instance = fs::canonicalize(h.join("device")).ok()?;
    let interface = instance.parent()?;
    if !read_text(instance.join("uevent"))?
        .lines()
        .any(|id| id == RECEIVER)
        || read_text(interface.join("bInterfaceNumber"))? != "03"
        || !descriptor_ok(&fs::read(instance.join("report_descriptor")).ok()?, 30)
    {
        return None;
    }
    Some(Identity {
        sys: h.into(),
        path: Path::new("/dev").join(name),
        instance,
        dev: read_text(h.join("dev"))?,
    })
}

pub(crate) struct Inventory {
    pub receiver: Result<Identity, Status>,
    pub cable: Option<Cable>,
}

pub(crate) fn discover() -> Inventory {
    scan_at(Path::new(SYS))
}

fn scan_at(root: &Path) -> Inventory {
    let mut receivers = Vec::new();
    let mut cables = Vec::new();
    let mut status = Status::NoDongle;
    let entries = match fs::read_dir(root) {
        Ok(v) => v,
        Err(e) => {
            return Inventory {
                receiver: Err(if e.kind() == io::ErrorKind::NotFound {
                    Status::NoDongle
                } else {
                    map_error(e)
                }),
                cable: None,
            };
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let hid = path.join("device");
        let Some(info) = read_text(hid.join("uevent")) else {
            continue;
        };
        let Some(id) = info.lines().find(|line| line.starts_with("HID_ID=")) else {
            continue;
        };
        if id == RECEIVER {
            if let Some(device) = identify(&path) {
                receivers.push(device);
            } else {
                status = Status::Unsupported;
            }
        } else if matches!(
            id,
            "HID_ID=0003:000003F0:00000B8D" | "HID_ID=0003:000003F0:00000D8D"
        ) && read_text(hid.join("../bInterfaceNumber")).as_deref() == Some("00")
            && fs::read(hid.join("report_descriptor")).is_ok_and(|desc| descriptor_ok(&desc, 36))
        {
            cables.push(Cable {
                product: format!("03f0:{}", id[id.len() - 4..].to_ascii_lowercase()),
                revision: read_text(hid.join("../../bcdDevice")).and_then(|v| revision(&v)),
            });
        }
    }
    let receiver = match receivers.len() {
        0 => Err(status),
        1 => Ok(receivers.remove(0)),
        _ => Err(Status::Multiple),
    };
    let cable = if cables.len() == 1 {
        cables.pop()
    } else {
        None
    };
    Inventory { receiver, cable }
}

pub(crate) struct Device {
    pub identity: Identity,
    file: File,
    sent: Option<Instant>,
}

pub(crate) fn map_error(err: io::Error) -> Status {
    match err.kind() {
        io::ErrorKind::PermissionDenied => Status::Denied,
        io::ErrorKind::NotFound => Status::NoDongle,
        io::ErrorKind::ResourceBusy | io::ErrorKind::WouldBlock => Status::Busy,
        _ => Status::IoError,
    }
}

fn open_locked(path: &Path) -> Result<File, Status> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)
        .map_err(map_error)?;
    // Wine can keep hidraw open throughout a game. Only a competing lock
    // prevents another HyperX Alpha session from owning the command channel.
    file.try_lock().map_err(|e| map_error(e.into()))?;
    Ok(file)
}

impl Device {
    pub fn open(identity: Identity) -> Result<Self, Status> {
        let file = open_locked(&identity.path)?;
        let metadata = file.metadata().map_err(map_error)?;
        let dev = metadata.rdev();
        if !metadata.file_type().is_char_device()
            || format!("{}:{}", major(dev), minor(dev)) != identity.dev
            || identify(&identity.sys).as_ref() != Some(&identity)
        {
            return Err(Status::Unsupported);
        }
        Ok(Self {
            identity,
            file,
            sent: None,
        })
    }
}

impl AsFd for Device {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.file.as_fd()
    }
}

pub(crate) fn wait_for(fds: &mut [PollFd<'_>], wait: Duration) -> io::Result<usize> {
    let timeout = Timespec::try_from(wait).map_err(|_| io::ErrorKind::InvalidInput)?;
    Ok(poll(fds, Some(&timeout))?)
}

impl Transport for Device {
    fn send(&mut self, frame: [u8; LEN]) -> io::Result<()> {
        if let Some(last) = self.sent {
            let pause = Duration::from_millis(100).saturating_sub(last.elapsed());
            if !pause.is_zero() {
                thread::sleep(pause);
            }
        }
        let n = self.file.write(&frame)?;
        self.sent = Some(Instant::now());
        // A second write would be a separate HID report.
        if n != LEN {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "incomplete HID report",
            ));
        }
        Ok(())
    }

    fn receive(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
        let mut fds = [PollFd::new(&self.file, PollFlags::IN)];
        if wait_for(&mut fds, wait)? == 0 {
            return Ok(None);
        }
        if !fds[0].revents().contains(PollFlags::IN) {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let mut bytes = [0; 64];
        match self.file.read(&mut bytes) {
            Ok(0) => Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => Ok(Some(bytes[..n].to_vec())),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// A single read-only refresh. Never opens a cabled headset.
pub fn scan() -> Snapshot {
    let devices = discover();
    let mut state = Snapshot {
        cable: devices.cable,
        ..Snapshot::default()
    };
    match devices.receiver.and_then(Device::open) {
        Ok(mut d) => {
            if let Err(e) = (Session {
                device: &mut d,
                state: &mut state,
            })
            .refresh()
            {
                state.transition(map_error(e));
            }
        }
        Err(status) => state.transition(status),
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_handle_allows_control_but_a_second_controller_must_wait() {
        let path = std::env::temp_dir().join(format!("hyperx-lock-{}", std::process::id()));
        let _other = File::create_new(&path).unwrap();
        let controller = open_locked(&path).unwrap();
        assert_eq!(open_locked(&path).unwrap_err(), Status::Busy);
        drop(controller);
        let _next = open_locked(&path).unwrap();
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn usb_versions_are_not_decimal_conversions() {
        assert_eq!(revision("3107").as_deref(), Some("3.1.0.7"));
        for bad in ["abcd", "042", "0000", " 3107", ""] {
            assert_eq!(revision(bad), None);
        }
    }

    #[test]
    fn distinguish_wired_and_receiver_collections() {
        let mut desc = [
            6, 0x43, 0xff, 10, 2, 2, 0xa1, 1, 0x85, 0x21, 0x95, 30, 0x75, 8, 0x15, 0, 0x26, 0xff,
            0, 9, 0, 0x81, 2, 9, 0, 0x91, 2, 0xc0,
        ];
        assert!(descriptor_ok(&desc, 30));
        assert!(!descriptor_ok(&desc, 36));
        desc[11] = 36;
        assert!(descriptor_ok(&desc, 36));
        assert!(!descriptor_ok(&desc, 30));
        desc[9] = 1;
        assert!(!descriptor_ok(&desc, 36));
    }
}

#[cfg(test)]
mod discovery {
    use super::*;
    use std::os::unix::fs::symlink;

    struct Bus(PathBuf);
    impl Drop for Bus {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn fake(bus: &Path, index: u8, id: &str, interface: &str, count: u8) {
        let collection = bus.join(format!("usb{index}")).join("interface/hid");
        fs::create_dir_all(&collection).unwrap();
        fs::write(collection.join("uevent"), id).unwrap();
        fs::write(collection.join("../bInterfaceNumber"), interface).unwrap();
        fs::write(collection.join("../../bcdDevice"), "3107").unwrap();
        fs::write(
            collection.join("report_descriptor"),
            [
                6, 0x43, 0xff, 10, 2, 2, 0xa1, 1, 0x85, 0x21, 0x95, count, 0x75, 8, 0x15, 0, 0x26,
                0xff, 0, 9, 0, 0x81, 2, 9, 0, 0x91, 2, 0xc0,
            ],
        )
        .unwrap();
        let sys = bus.join(format!("hidraw{index}"));
        fs::create_dir(&sys).unwrap();
        symlink(&collection, sys.join("device")).unwrap();
        fs::write(sys.join("dev"), format!("243:{index}")).unwrap();
    }

    #[test]
    fn no_cable_fallback_or_guess_when_two_receivers_exist() {
        let temp = std::env::temp_dir().join(format!("hyperx-test-{}", std::process::id()));
        fs::create_dir(&temp).unwrap();
        let root = Bus(temp);
        let dir = &root.0;
        assert_eq!(scan_at(dir).receiver, Err(Status::NoDongle));
        fake(dir, 5, "HID_ID=0003:000003F0:00000B8D", "00", 36);
        let inv = scan_at(dir);
        assert_eq!(inv.receiver, Err(Status::NoDongle));
        assert_eq!(
            inv.cable.unwrap(),
            Cable {
                product: "03f0:0b8d".into(),
                revision: Some("3.1.0.7".into())
            }
        );
        fake(dir, 7, RECEIVER, "03", 36);
        fake(dir, 9, RECEIVER, "00", 30);
        assert_eq!(scan_at(dir).receiver, Err(Status::Unsupported));
        fake(dir, 12, RECEIVER, "03", 30);
        assert_eq!(
            scan_at(dir).receiver.unwrap().path,
            Path::new("/dev/hidraw12")
        );
        fake(dir, 13, RECEIVER, "03", 30);
        assert_eq!(scan_at(dir).receiver, Err(Status::Multiple));
    }
}
