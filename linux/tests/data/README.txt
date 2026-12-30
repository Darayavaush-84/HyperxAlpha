Cloud Alpha Wireless receiver 03f0:098d, 30 December 2026

radio.txt contains the meaningful prefixes of actual receiver replies. Each
[section] starts a separate capture. A line with > gives the request code, a
line with < the bytes returned by the receiver, in hexadecimal. The physical
mute button was pressed and released twice, once per state change.
Timing, paths, identifiers and unused bytes are intentionally omitted.
The test pads the received prefixes to 31 bytes. This tests the decoded fields,
not the unused tail or the transport timing. No audio data was recorded.

The two sections labelled cavo were read through the receiver while the
headset was charging. The separate USB-C firmware query used a 37-byte report
on 03f0:0b8d. The desktop app only reads the USB revision of that interface.
