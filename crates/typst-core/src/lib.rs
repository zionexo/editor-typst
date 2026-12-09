//! `typst-core` — crate di dominio puro di Typster.
//!
//! Nessuna dipendenza da `tauri`: la compilazione, l'assistenza IDE, la
//! gestione di pacchetti/progetti e la configurazione vivono qui, testabili
//! headless (vedi PROGETTO.md §5, DECISIONI.md D-003). Il guscio Tauri
//! (`src-tauri`) e il frontend dipendono da questo crate, mai il contrario.
//!
//! # Moduli
//! - [`world`]: `EditorWorld`, l'unico tipo che implementa `typst::World` e
//!   `typst_ide::IdeWorld` — compilazione, render SVG/PDF, IDE (completamento,
//!   hover, jump sorgente↔anteprima).
//! - [`esporta`]: opzioni e logica pura dell'export (intervalli di pagine,
//!   standard PDF/A, limiti PNG, nomi dei file per pagina).
//! - [`immagini`]: salvataggio in `img/` di un'immagine incollata dagli appunti.
//! - [`indice`]: indice dei titoli del documento compilato (F5-020).
//! - [`albero`]: albero dei file della cartella-progetto, sola consultazione (F5-021).
//! - [`cronologia`]: cronologia locale delle versioni di un documento (F5-013).
//! - [`esterni`]: logica pura del controllo dei file modificati da fuori
//!   (F5-022): anti-loop, macchina a stati, batching, decisione, integrità.
//! - [`sorveglianza`]: watcher `notify`, elaborazione dei batch di eventi e
//!   scritture registrate (F5-022).
//! - [`config`]: snippet riutilizzabili e impostazioni utente, letti da file
//!   esterni versionabili (scrittura atomica inclusa).
//! - [`packages`]: indice di Typst Universe, installazione `@preview`,
//!   creazione di progetti da template, pubblicazione `@local`.
//! - [`pacchetti_incorporati`]: pacchetto `gantt-newgen` incorporato
//!   nell'eseguibile, servito come ripiego di `@local` (l'installato prevale).
//! - [`progetto`]: rilevamento dell'entrypoint di una cartella-progetto.
//! - [`markdown`]: conversione bidirezionale Markdown ↔ Typst (Fase 6).
//! - [`modelli`]: modelli di documento con campi e segnaposto (intestazione
//!   `// @…`, modelli integrati e dell'utente).
//! - [`conversione`]: esportazioni pure da sorgente Typst in testo semplice,
//!   HTML5 e LaTeX, con elenco degli avvisi sulle perdite.

pub mod albero;
pub mod config;
pub mod conversione;
pub mod cronologia;
pub mod esporta;
pub mod esterni;
pub mod immagini;
pub mod indice;
mod markdown;
pub mod modelli;
pub mod pacchetti_incorporati;
pub mod packages;
mod progetto;
pub mod sorveglianza;
mod world;

pub use config::{scrivi_atomico, Impostazioni, Snippet};
pub use conversione::file::{
    ha_errori_sintassi, incorpora_immagine_da, md_dentro_il_progetto, opzioni_html_autonomo,
    opzioni_html_autonomo_con_tetti, opzioni_html_progetto, opzioni_md_per_documento,
    verifica_destinazione_conversione,
};
pub use conversione::{
    data_uri, typst_a_html, typst_a_latex, typst_a_testo, Conversione, OpzioniHtml, OpzioniLatex,
    OpzioniTesto, RisolviImmagine,
};
pub use esporta::{OpzioniPdf, StandardPdf};
pub use indice::VoceIndice;
pub use markdown::{
    md_a_typst, md_a_typst_con_opzioni, typst_a_md, typst_a_md_con_avvisi, OpzioniMd,
};
pub use packages::EsitoElenco;
pub use progetto::{rileva_entrypoint, EntrypointRilevato};
pub use world::{
    Completamento, Diagnostico, EditorWorld, FontPrecaricabili, MetadatiPagina,
    PaginaDaRenderizzare, PaginaSvg, PagineDaEsportare, Posizione, RisultatoCompilazione,
    RisultatoCompletamento,
};

/// Nome della cartella dati del prodotto (sotto `config_dir()` e `cache_dir()`).
///
/// Centralizzato qui, come `AGENTE_UTENTE`, per non avere valori incoerenti
/// fra configurazione (`config.rs`) e cache (`packages.rs`).
pub(crate) const NOME_CARTELLA_DATI: &str = "typster";

/// Nome del file del registro dei crash, sotto `<config_dir>/typster/`.
const NOME_FILE_CRASH: &str = "crash.log";

/// Riga del registro dei crash: `<ora UTC RFC 3339> <posizione> <messaggio>`.
///
/// Funzione pura (testabile): una sola riga, con i ritorni a capo del messaggio
/// resi visibili come `\n` così ogni panic occupa esattamente una riga.
pub fn riga_crash(ora: chrono::DateTime<chrono::Utc>, posizione: &str, messaggio: &str) -> String {
    let messaggio = messaggio.replace('\r', "").replace('\n', "\\n");
    format!(
        "{} [{}] {}\n",
        ora.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        posizione,
        messaggio
    )
}

/// Appende una riga di crash (ora UTC corrente) a `<config_dir>/typster/crash.log`.
///
/// Pensata per il panic hook del guscio (con `panic = "abort"` e sottosistema
/// `windows` un panic altrimenti non lascia traccia): **best effort**, ogni
/// errore di I/O è ignorato e non va mai in panic.
pub fn registra_crash(posizione: &str, messaggio: &str) {
    let Some(base) = dirs::config_dir() else {
        return;
    };
    registra_crash_in(
        &base.join(NOME_CARTELLA_DATI),
        chrono::Utc::now(),
        posizione,
        messaggio,
    );
}

/// Implementazione testabile di [`registra_crash`]: cartella e ora espliciti,
/// così i test non scrivono nel `crash.log` vero dell'utente.
fn registra_crash_in(
    cartella: &std::path::Path,
    ora: chrono::DateTime<chrono::Utc>,
    posizione: &str,
    messaggio: &str,
) {
    use std::io::Write;
    if std::fs::create_dir_all(cartella).is_err() {
        return;
    }
    let riga = riga_crash(ora, posizione, messaggio);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(cartella.join(NOME_FILE_CRASH))
    {
        let _ = file.write_all(riga.as_bytes());
    }
}

/// User-Agent condiviso per tutte le richieste HTTP verso Typst Universe
/// (download di pacchetti `@preview` e font di sistema via `typst-kit`).
///
/// Centralizzato qui — anziché duplicato in `world.rs` e `packages.rs`, che
/// creano ciascuno un proprio `SystemPackages` stateless — così le due parti
/// del crate non possano mai finire con User-Agent incoerenti.
pub(crate) const AGENTE_UTENTE: &str = concat!("typster/", env!("CARGO_PKG_VERSION"));

/// Suffisso univoco (PID + nanosecondi correnti) per nomi di file/cartelle
/// temporanei: il solo PID potrebbe ripresentarsi (riuso da parte dell'OS) e
/// collidere con un residuo lasciato da un crash precedente.
pub(crate) fn suffisso_univoco() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    )
}

/// Crea un handle ai pacchetti standard (`@preview` via download di sistema,
/// `@local`/dati via le directory standard dell'OS). Stateless: ogni chiamata
/// crea un'istanza indipendente, così le operazioni di rete non condividono
/// stato con il `World` persistente né fra loro. Il downloader ha timeout di
/// connessione, lettura e scrittura finiti (A2, vedi `DownloaderPacchetti`).
pub(crate) fn crea_system_packages() -> typst_kit::packages::SystemPackages {
    typst_kit::packages::SystemPackages::new(packages::DownloaderPacchetti::default())
}

/// Come [`crea_system_packages`], per la compilazione (`EditorWorld`): stesse
/// cartelle dati e cache, ma un downloader che non scarica mai (PEN-004,
/// decisione 2026-12-09). [`crea_system_packages`] resta per i gesti espliciti.
pub(crate) fn crea_system_packages_senza_rete() -> typst_kit::packages::SystemPackages {
    typst_kit::packages::SystemPackages::new(packages::DownloaderAssente)
}

/// Tetto di dimensione del testo di un documento letto dal disco per l'editor
/// (50 MiB, C7(b)). Un documento Typst o Markdown reale sta sotto pochi MiB; un
/// file molto più grande farebbe allocare tutta la memoria e passerebbe intero
/// per l'IPC, bloccando l'app. Vale anche per ogni file del progetto letto
/// dalla compilazione (`#read`, `#image`, `#include`, dati; PEN-003).
pub const MAX_BYTE_TESTO: u64 = 50 * 1024 * 1024;

/// Legge per intero il testo UTF-8 di un documento destinato all'editor, con
/// il tetto [`MAX_BYTE_TESTO`] applicato **prima** di leggere.
///
/// # Errori
/// - gli errori di apertura e lettura del file;
/// - `FileTooLarge` se il file supera il tetto (anche se cresce durante la
///   lettura), con un messaggio che dice dimensione e tetto;
/// - `InvalidData` se il contenuto non è UTF-8.
pub fn leggi_testo_limitato(percorso: &std::path::Path) -> std::io::Result<String> {
    let file = std::fs::File::open(percorso)?;
    // Dimensione dallo stesso handle che si legge: nessuna finestra fra controllo
    // e apertura.
    let dichiarata = file.metadata()?.len();
    testo_entro_il_tetto(file, dichiarata, MAX_BYTE_TESTO)
}

/// Cuore di [`leggi_testo_limitato`], con sorgente, dimensione dichiarata e
/// tetto espliciti per poterlo esercitare nei test senza file da 50 MiB.
fn testo_entro_il_tetto(
    sorgente: impl std::io::Read,
    dichiarata: u64,
    tetto: u64,
) -> std::io::Result<String> {
    let byte = byte_entro_il_tetto(sorgente, dichiarata, tetto)?;
    String::from_utf8(byte).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Legge per intero `sorgente` (lunga `dichiarata` byte secondo il file
/// system) senza mai allocare oltre `tetto` (PEN-003: anche i file che la
/// compilazione chiede al `World`, come `#read` e `#image`).
///
/// # Errori
/// Gli errori di lettura e `FileTooLarge` se il contenuto supera il tetto,
/// controllato **prima** di leggere e di nuovo dopo (file cresciuto nel frattempo).
pub(crate) fn byte_entro_il_tetto(
    sorgente: impl std::io::Read,
    dichiarata: u64,
    tetto: u64,
) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mib = |n: u64| format!("{:.1}", n as f64 / (1024.0 * 1024.0)).replace('.', ",");
    let troppo_grande = |dimensione: String| {
        std::io::Error::new(
            std::io::ErrorKind::FileTooLarge,
            format!(
                "file troppo grande: {dimensione}, il massimo è {tetto} byte ({} MiB)",
                mib(tetto)
            ),
        )
    };
    if dichiarata > tetto {
        return Err(troppo_grande(format!(
            "{dichiarata} byte ({} MiB)",
            mib(dichiarata)
        )));
    }
    // `dichiarata <= tetto`: la capacità iniziale è limitata.
    let mut byte = Vec::with_capacity(usize::try_from(dichiarata).unwrap_or(0));
    // `take(tetto + 1)`: un file cresciuto dopo il controllo non si legge oltre.
    sorgente.take(tetto + 1).read_to_end(&mut byte)?;
    if byte.len() as u64 > tetto {
        return Err(troppo_grande(format!(
            "oltre {tetto} byte (è cresciuto durante la lettura)"
        )));
    }
    Ok(byte)
}

/// Svuota completamente la cache di memoizzazione di `comemo`.
///
/// Usata dopo una pubblicazione `@local` o un'installazione riuscita. Non è
/// questa chiamata a far vedere il pacchetto nuovo: `comemo` riverifica le
/// letture dal `World` e non nasconde un esito cambiato. Il `NotFound` di una
/// compilazione precedente resta invece nel `FileStore` dell'`EditorWorld`, e
/// lo toglie `EditorWorld::compila`, che resetta il magazzino dopo un errore
/// di caricamento (A1). Qui si libera solo la memoria di `comemo`.
///
/// # Nota di implementazione
/// Delega a `typst::comemo::evict` — il `comemo` **ri-esportato dal crate
/// `typst`** — l'unica istanza che traccia il `World`. Non esiste una
/// dipendenza diretta da `comemo`: due versioni separate darebbero due cache
/// distinte, e sfrattare quella sbagliata sarebbe un no-op silenzioso.
pub fn invalida_cache() {
    typst::comemo::evict(0);
}

#[cfg(test)]
#[path = "../tests/unit/lib.rs"]
mod test;
