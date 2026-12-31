# HyperX Alpha 0.3.2

Pannello indipendente in Rust e Tauri per le **HyperX Cloud Alpha Wireless di prima generazione** con dongle USB HP `03f0:098d`. Usa il driver audio USB di Linux e gestisce i comandi proprietari tramite HID.

## Installare o aggiornare da GitHub

Su **Arch Linux e CachyOS x86_64** apri un terminale come utente normale ed esegui lo stesso comando per la prima installazione e per gli aggiornamenti.

```sh
curl -fsSL https://raw.githubusercontent.com/Darayavaush-84/HyperxAlpha/main/setup.sh | bash
```

Il comando esegue [setup.sh dal ramo main](https://github.com/Darayavaush-84/HyperxAlpha/blob/main/setup.sh). Scarica il pacchetto già compilato dell’ultima release e ne controlla SHA-256, nome, versione e architettura. Solo l’installazione con Pacman richiede `sudo`. Leggi il riepilogo e conferma dal terminale.

Se l’app è aperta, quando richiesto scegli **Esci** nell’area di notifica e premi Invio nel terminale. Le impostazioni e i profili restano salvati. Lo script evita di reinstallare la stessa versione e di tornare a una precedente. Al termine riapri **HyperX Alpha** dal menu.

Per verificare il download senza installare nulla e senza chiudere l’app puoi usare l’opzione `--check`.

```sh
curl -fsSL https://raw.githubusercontent.com/Darayavaush-84/HyperxAlpha/main/setup.sh | bash -s -- --check
```

Il checksum pubblicato nella stessa release verifica l’integrità del file. Manca una firma indipendente. Per l’[installazione manuale](#installazione-manuale) puoi anche scaricare il pacchetto e il file dei checksum separatamente.

## Avvio

Da questa cartella puoi compilare e provare la demo senza aprire il dongle o l’audio.

```sh
cargo build --release --locked
./target/release/hyperx-alpha --demo
```

Dopo l’installazione puoi aprire **HyperX Alpha** dal menu o usare uno dei comandi seguenti.

| Comando | Comportamento |
|---|---|
| `hyperx-alpha` | Pannello con controlli e profili salvati |
| `hyperx-alpha --demo` | Dispositivo simulato e profili in memoria, nessun filtro o notifica reale |
| `hyperx-alpha --read-only` | Stati reali e configurazione salvata, senza applicare effetti o comandi di modifica |
| `hyperx-alpha --tray` | Avvio nell’area di notifica |
| `hyperx-alpha --status` | Lettura HID singola nel terminale |
| `hyperx-alpha --json` | Lettura HID singola in JSON |
| `hyperx-alpha --watch` | Monitor HID in JSON fino a Ctrl+C |

Puoi aprire il pannello durante una chiamata Discord o una partita, anche quando Wine tiene aperto il ricevitore. Un secondo avvio della stessa modalità grafica riapre il pannello. La demo può convivere con l’app reale.

Se compare «Ricevitore occupato», controlla se un’altra istanza, anche nella tray o nel terminale, ha bloccato il ricevitore. L’app riprova automaticamente. Usa un solo programma alla volta per inviare comandi alle cuffie perché alcuni programmi, come la vecchia versione Python, ignorano il blocco. Non avviare l’app con sudo.

## Lingua

L’app segue la lingua del desktop. Apri **Impostazioni → Lingua** e scegli **Sistema** o una delle otto lingue disponibili.

English · Italiano · Deutsch · Français · Español · Polski · Svenska · Norsk bokmål

La finestra e il menu nell’area di notifica cambiano subito. Anche le notifiche della batteria e i successivi comandi da terminale usano la preferenza salvata. Se la lingua del sistema non è disponibile viene usato l’inglese. Il menu applicazioni di KDE segue la lingua del desktop.

La scelta viene salvata insieme alle preferenze. In modalità demo vale per la singola sessione. In sola lettura viene mostrata la scelta salvata. I nomi dei profili personali e le chiavi dei comandi JSON restano invariati. La lingua degli annunci vocali emessi dalla cuffia dipende dal firmware.

## Panoramica

- **Microfono** mostra lo stato dell’asta e il mute della cuffia. Il pulsante Silenzia invia un comando esplicito al dongle e controlla la risposta. Il dispositivo può emettere un tono o un annuncio. Se anche Linux è silenziato, la riattivazione avviene in due passaggi distinti. In **Dettagli dispositivo** trovi i due stati separati e il controllo del mute di Linux. Un’app di chiamata può avere un altro mute locale.
- **Volume microfono e cuffie** regola solo i nodi USB HyperX del mixer di Linux. Il cursore va da 0 a 100% e mantiene il bilanciamento stereo. Se il microfono è silenziato o la sua presenza è incerta, il controllo del livello resta bloccato. L’app non registra la voce e non riapre il microfono all’avvio. Il mixer del sistema può ricordare le proprie regolazioni.
- **Ritorno voce** consente di sentirsi in cuffia. Il livello da −4 a 18 segue la scala interna della cuffia. Serve l’asta inserita, con ritorno attivo e mute fisico disattivato.
- **Cuffie** permette di attivare gli annunci vocali e impostare lo spegnimento dopo 10, 20 o 30 minuti di inattività oppure Mai. Ogni modifica HID è seguita da una rilettura. L’app non invia nuovamente un comando se la conferma è ambigua.
- **Dettagli dispositivo** distingue il firmware del ricevitore dalla revisione USB della cuffia, visibile con un cavo USB-C dati. Il collegamento via cavo è opzionale. L’audio continua a passare dal dongle. L’app non scrive il firmware.

## Audio

Al primo avvio la riproduzione è stereo e l’equalizzatore è spento. Scegli un profilo e accendi **Equalizzatore**. Ogni cursore regola una banda da −10 a +10 dB a passi di 0,1. La modifica si applica al rilascio o con le frecce. Fai doppio clic per azzerare una banda. Con l’equalizzatore spento puoi preparare una curva senza applicarla.

**Flat** azzera la correzione software. Bilanciato, Gioco, Chat vocale, Più bassi, Meno bassi, Più alti e Meno alti sono adattamenti dei sette profili del modello in NGENUITY Legacy 2.39.0.0. Le frequenze sono 32, 64, 125, 250, 500 Hz e 1, 2, 4, 8, 16 kHz. I filtri Linux utilizzano Q pari a √2. I guadagni seguono la scala di comando Windows. La risposta acustica dei filtri proprietari resta da misurare.

**Salva** crea un profilo personale. Puoi conservarne 32, con un nome di massimo 40 caratteri. Per aggiornare un profilo usa lo stesso nome e conferma la sovrascrittura. La matita consente di rinominarlo o eliminarlo. L’eliminazione mantiene la curva corrente per evitare cambi di livello improvvisi.

**Compensazione EQ** indica l’attenuazione automatica calcolata sull’intera curva. Un profilo con bande molto amplificate può suonare più piano. Il filtro limita i campioni finali a ±0,98 per gestire eventuali picchi residui. Non garantisce l’assenza di distorsioni su qualsiasi materiale.

**Audio spaziale** funziona anche a equalizzatore spento. Se un gioco genera già audio binaurale per cuffie, scegli Stereo. Quando le sorgenti attive hanno un formato univoco l’app mostra il numero di canali che riceve da PipeWire.

In **5.1** e **7.1** il cursore **Ambiente** regola le riflessioni ricavate dai due canali anteriori. Il valore iniziale è 70%. Trascina il cursore e rilascialo oppure usa le frecce. La stessa impostazione vale per entrambe le modalità e viene conservata passando a Stereo. I profili EQ restano indipendenti.

- Per confrontare le modalità con un **video stereo**, scegli una scena con una voce centrale. Porta Ambiente a 0% e poi a 100%. A zero rimangono i canali originali. In 5.1 le riflessioni simulano una coppia di diffusori dietro di te. In 7.1 si aggiungono i laterali. Il filtro usa tempi diversi per i due lati anche quando la voce arriva uguale a entrambe le orecchie. Una traccia stereo non consente di ricostruire i suoni posteriori originali.
- Con una **sorgente multicanale** seleziona il formato anche nel gioco o nel lettore. Le coppie laterali e posteriori condividono le direzioni ±110° in 5.1. In 7.1 le posizioni sono ±90° e ±150°. Il centro e gli effetti a bassa frequenza arrivano a entrambe le orecchie. A 0% i canali surround della sorgente continuano a essere elaborati. L’app usa il modello MIT KEMAR, con uscita a due canali verso il dongle. La resa varia da una persona all’altra. Il software DTS di Windows non è incluso.
- Per mantenere il **livello** vicino allo Stereo la compensazione agisce sulla banda interessata dalle riflessioni. Il limitatore stereo conserva un anticipo di 5 ms. Il livello effettivo dipende dal contenuto. Inizia a volume moderato. L’app non regola automaticamente il mixer di Linux.

**Durante la riproduzione** puoi passare fra le tre modalità. All’avvio con Stereo e Flat o EQ spento il percorso è diretto. Alla prima attivazione degli effetti PipeWire prepara il filtro, operazione che può richiedere una breve inizializzazione. Da quel momento il programma mantiene gli stessi collegamenti anche tornando a Stereo o spegnendo l’EQ. In Stereo i due canali anteriori attraversano il percorso senza riflessioni. Il limitatore rimane disponibile e gli eventuali canali aggiuntivi vengono miscelati in stereo.

La catena temporanea rimane attiva anche nella tray e viene rimossa con Esci o alla perdita della connessione. Alla riapertura e alla riconnessione vengono riapplicate le scelte software salvate. L’app non cambia l’uscita predefinita. Se scolleghi il dongle, il sistema può trasferire le applicazioni su un’altra uscita secondo le proprie regole. L’app non interviene sull’equalizzatore interno della cuffia.

## Batteria e impostazioni

L’indicatore usa la percentuale comunicata dal dispositivo. L’ingranaggio permette di selezionare il tema e le notifiche al 20%, 10%, 5% e 100%. Inizialmente è attiva solo la soglia del 10%. Le notifiche sono silenziose e richiedono l’app in esecuzione. Il 100% viene segnalato dopo aver osservato una carica in corso. L’avviso si riferisce alla percentuale dichiarata.

Le ore residue sono una stima dello storico di collegamento. Il calcolo richiede almeno 5 ore osservate e 5 punti di calo, con un ritmo di scarica plausibile. Vengono esclusi ricarica, cavo dati rilevato, salti di livello anomali e intervalli oltre 100 secondi. Il tempo collegato può includere pause di ascolto. **Azzera storico** elimina le statistiche apprese e conserva le soglie. La freccia verso il basso riduce l’app nella tray, la chiusura normale termina il programma. Nessun avvio automatico.

Lingua, profili, stato degli effetti e soglie vengono scritti in `$XDG_CONFIG_HOME/hyperx-alpha/settings.json`. Le statistiche aggregate e le segnalazioni già effettuate vanno in `$XDG_STATE_HOME/hyperx-alpha/battery.json`. Le cartelle predefinite sono `~/.config` e `~/.local/state`. Il tema usa l’archiviazione locale della finestra. Non vengono memorizzati campioni audio.

## Arch e CachyOS

Il pacchetto contiene eseguibile, voce del menu, icona, documentazione, licenze e una regola udev limitata all’interfaccia HID del dongle. Il permesso segue la sessione locale attiva. Le interfacce audio, seriale e USB-C restano invariate.

### Installazione manuale

Scarica `hyperx-alpha-0.3.2-1-x86_64.pkg.tar.zst` e `SHA256SUMS` dalla [release 0.3.2](https://github.com/Darayavaush-84/HyperxAlpha/releases/tag/0.3.2) in una cartella vuota. Chiudi l’app anche nell’area di notifica. Apri un terminale nella cartella ed esegui le due righe insieme.

```sh
sha256sum --check --ignore-missing SHA256SUMS &&
  sudo pacman -U ./hyperx-alpha-0.3.2-1-x86_64.pkg.tar.zst
```

Se il ricevitore era già inserito e compare «Accesso negato», ricollegalo al termine di eventuali chiamate. Per disinstallare il pacchetto usa `sudo pacman -R hyperx-alpha`.

### Compilazione dai sorgenti

Gli effetti usano PipeWire con filter-chain, WirePlumber 0.5 o successivo, libmysofa e il limitatore LADSPA incluso in swh-plugins. Per il mixer servono PipeWire Pulse e pactl. Le notifiche usano libnotify. Per creare il pacchetto servono Rust stabile con Cargo, GTK 3, WebKitGTK 4.1, libayatana-appindicator, gli strumenti di base di Arch, pkgconf, desktop-file-utils, Node.js e systemd. Il primo build può richiedere la rete per le dipendenze in `Cargo.lock`. Lo script prepara il pacchetto senza installarlo.

```sh
./packaging/package.sh
cd dist/0.3.2-1
sha256sum -c SHA256SUMS
```

Prima dell’aggiornamento chiudi la versione in esecuzione anche nella tray. Dalla cartella del pacchetto verificato puoi installare con il comando seguente.

```sh
sudo pacman -U ./hyperx-alpha-0.3.2-1-x86_64.pkg.tar.zst
```

## Verifiche

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo test --locked --no-default-features --all-targets
node tests/catalogs.cjs
node tests/ui.cjs
python3 -IB tests/audio_engine_lab.py
python3 -IB tests/desktop_lab.py
python3 -IB tests/continuity.py
```

Le suite Rust ordinarie non aprono dispositivi reali. I dati in `tests/data/` contengono prefissi anonimi di 39 risposte e 5 eventi. La build senza funzionalità predefinite permette la sola diagnostica da terminale. Il test dei cataloghi verifica i riferimenti ai messaggi, i segnaposto e le voci KDE. Il test UI prova il cambio tra tutte le lingue con equalizzatore attivo. Usa `playwright-core` e una comunicazione Tauri simulata. `CHROMIUM` può indicare il percorso di un browser Chromium locale.

I test Python eseguono i test Rust contrassegnati come ignorati in ambienti privati. Servono NumPy, gli strumenti PipeWire e WirePlumber, il modello MIT KEMAR, libpulse, dbus-python e PyGObject. Il banco audio controlla le curve, i canali, la protezione dei picchi e il ripristino degli instradamenti su uscite virtuali. Verifica anche il livello e la separazione fra le orecchie con diversi segnali stereo e controlla che a 0% le riflessioni scompaiano senza perdere i canali surround originali. Il banco desktop usa un microfono virtuale privo di ingresso fisico e un servizio di notifiche privato. La prova di continuità controlla i collegamenti e misura il segnale virtuale durante i cambi fra Stereo, 5.1 e 7.1 con un singolo lettore aperto. Queste prove non misurano il ritardo radio o il suono negli auricolari.

Il test facoltativo `python3 -IB tests/video_lab.py` usa FFmpeg per generare un video locale e lo riproduce con Playwright in un browser isolato. Imposta `CHROMIUM` al percorso del browser e, se necessario, `NODE_PATH` alla cartella contenente playwright-core. Il test richiede un ambiente senza dispositivi audio fisici e controlla che il video prosegua con una sola chiamata Play. Misura l’uscita virtuale anche durante la prova del cursore Ambiente.
