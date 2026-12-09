//! Ecosistema dei pacchetti Typst: indice di Typst Universe, installazione
//! `@preview`, creazione di progetti da template e pubblicazione `@local`.
//!
//! Modulo indipendente dal `World`: `installa`/`nuovo_da_template` creano un
//! proprio `SystemPackages` (con lo stesso downloader e le stesse cache
//! standard), così un download di rete non contende mai il lock del `World`
//! con `compila`/`completa`/`tooltip` (vedi DECISIONI.md F3-001).

use std::any::Any;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use typst::syntax::ast;
use typst::syntax::package::{
    PackageInfo, PackageManifest, PackageSpec, PackageVersion, VersionBound, VersionlessPackageSpec,
};
use typst::syntax::{LinkedNode, SyntaxKind, VirtualPath};
use typst_kit::downloader::Downloader;
use typst_kit::packages::{FsPackages, SystemPackages};

use crate::crea_system_packages;

/// URL dell'indice dei pacchetti `@preview` di Typst Universe.
const URL_INDICE: &str = "https://packages.typst.org/preview/index.json";
/// Freschezza massima della cache locale dell'indice prima di ritentare la rete.
const TTL_CACHE: Duration = Duration::from_secs(30 * 60);
/// Limite di lettura del corpo dell'indice scaricato (64 MiB): `ureq` 2.x
/// capperebbe altrimenti `into_string()` a ~10 MiB, con fallimento silenzioso
/// (degrado su cache/errore) non appena l'indice reale di Typst Universe
/// superasse quella soglia.
const LIMITE_DOWNLOAD_INDICE: u64 = 64 * 1024 * 1024;
/// Limite dimensione di un documento pubblicato come pacchetto `@local` (~10 MiB).
const LIMITE_PUBBLICAZIONE: usize = 10 * 1024 * 1024;
/// Livello di linguaggio Typst dichiarato nei pacchetti `@local` generati.
const VERSIONE_COMPILATORE: &str = "0.15";

/// Metadati di un pacchetto per il browser di Typst Universe.
#[derive(Debug, Clone, Serialize)]
pub struct PacchettoInfo {
    pub nome: String,
    pub versione: String,
    pub descrizione: String,
    pub autori: Vec<String>,
    pub licenza: Option<String>,
    pub categorie: Vec<String>,
    pub parole_chiave: Vec<String>,
    pub repository: Option<String>,
    pub e_template: bool,
}

/// Esito di [`elenca`]: pacchetti trovati + se provengono da cache stantia.
#[derive(Debug, Clone, Serialize)]
pub struct EsitoElenco {
    pub pacchetti: Vec<PacchettoInfo>,
    /// `true` se l'indice mostrato proviene da una cache scaduta perché la
    /// rete non era raggiungibile (offline-first, vedi DECISIONI.md F3-001).
    pub stantia: bool,
}

/// Progetto creato da un template: cartella radice ed entrypoint assoluto.
#[derive(Debug, Clone)]
pub struct ProgettoCreato {
    pub dir_progetto: PathBuf,
    pub entrypoint: PathBuf,
}

/// Nomi riservati dal filesystem Windows (case-insensitive): usarli come nome
/// di una cartella (anche con estensione, es. `con.txt`) fa fallire
/// `create_dir_all`/`create_dir` con un errore di sistema opaco, invece di un
/// rifiuto esplicito e comprensibile qui a monte.
const NOMI_RISERVATI_WINDOWS: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Valida un nome pacchetto (`^[a-z0-9-]+$`, come richiesto da Typst
/// Universe), rifiutando anche i nomi riservati dal filesystem Windows (vedi
/// [`NOMI_RISERVATI_WINDOWS`]): pur essendo già vincolato a `[a-z0-9-]+`, un
/// nome come `con` o `com1` diventa comunque la cartella `pubblica_in`/
/// `nuovo_da_template` provano a creare su disco, e su Windows fallirebbe
/// con un errore poco comprensibile.
fn valida_nome(nome: &str) -> Result<(), String> {
    let valido = !nome.is_empty()
        && nome
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !valido {
        return Err(format!(
            "nome pacchetto non valido: '{nome}' (atteso [a-z0-9-]+)"
        ));
    }
    if NOMI_RISERVATI_WINDOWS
        .iter()
        .any(|riservato| nome.eq_ignore_ascii_case(riservato))
    {
        return Err(format!(
            "nome pacchetto non valido: '{nome}' è un nome riservato dal filesystem Windows"
        ));
    }
    Ok(())
}

/// Valida (`^\d+\.\d+\.\d+$`) e converte una versione `major.minor.patch`.
fn valida_versione(versione: &str) -> Result<PackageVersion, String> {
    let parti: Vec<&str> = versione.split('.').collect();
    let valida = parti.len() == 3
        && parti
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    if !valida {
        return Err(format!(
            "versione non valida: '{versione}' (atteso major.minor.patch)"
        ));
    }
    versione
        .parse::<PackageVersion>()
        .map_err(|e| format!("versione non valida: '{versione}': {e}"))
}

// ---------------------------------------------------------------------
// 3.1 — Indice di Typst Universe
// ---------------------------------------------------------------------

/// Restituisce l'elenco dei pacchetti `@preview` di Typst Universe.
///
/// Offline-first: usa la cache locale se fresca (TTL 30 minuti), a meno che
/// `forza` non richieda comunque un tentativo di rete. Se la rete non è
/// raggiungibile, ripiega sulla cache anche se stantia. Fallisce solo se non
/// c'è alcun dato disponibile (né rete né cache).
pub fn elenca(forza: bool) -> Result<EsitoElenco, String> {
    let percorso_cache = percorso_cache_indice()?;

    if !forza && cache_fresca(&percorso_cache) {
        let dalla_cache = std::fs::read_to_string(&percorso_cache)
            .ok()
            .and_then(|testo| analizza_indice(&testo).ok());
        if let Some(pacchetti) = dalla_cache {
            return Ok(EsitoElenco {
                pacchetti,
                stantia: false,
            });
        }
        // Cache "fresca" ma illeggibile/corrotta: si prosegue col tentativo
        // di rete qui sotto invece di fallire subito.
    }

    gestisci_esito_rete(scarica_indice(), &percorso_cache)
}

/// Interpreta l'esito del download dell'indice: scrive la cache su successo,
/// oppure ripiega su di essa (se presente e valida) su fallimento — sia un
/// fallimento di rete, sia una risposta 200 con corpo non-JSON (tipico di un
/// captive portal/proxy che intercetta la richiesta con una pagina HTML: un
/// simile corpo non è un indice valido, ma non è nemmeno un errore di rete in
/// senso stretto, quindi non deve propagare subito l'errore invece di
/// ripiegare sulla cache, cfr. DECISIONI.md F3-001 offline-first). Pura
/// rispetto all'esito di rete (passato già come `Result`): testabile senza
/// toccare la rete reale, iniettando un successo/fallimento sintetico.
fn gestisci_esito_rete(
    esito_rete: Result<String, String>,
    percorso_cache: &Path,
) -> Result<EsitoElenco, String> {
    match esito_rete {
        Ok(testo) => match analizza_indice(&testo) {
            Ok(pacchetti) => {
                // Scrittura della cache: best-effort, non deve impedire di
                // restituire il risultato appena scaricato. Atomica (temp +
                // rename, crea anche la cartella): un crash a metà non lascia
                // un JSON troncato che farebbe fallire il ripiego offline.
                let _ = crate::config::scrivi_atomico(percorso_cache, testo.as_bytes());
                Ok(EsitoElenco {
                    pacchetti,
                    stantia: false,
                })
            }
            // Risposta 200 ma corpo non analizzabile come indice: ripiega
            // sulla cache invece di propagare subito l'errore di parsing
            // (NON scrive questo corpo in cache: sovrascriverebbe una cache
            // buona esistente con una risposta corrotta).
            Err(errore_parsing) => ripiega_su_cache(percorso_cache, &errore_parsing),
        },
        Err(errore_rete) => ripiega_su_cache(percorso_cache, &errore_rete),
    }
}

/// Ripiego offline comune ai due fallimenti di [`gestisci_esito_rete`] (rete
/// irraggiungibile, o risposta 200 con corpo non valido): la cache, se
/// presente, fa da fonte anche se NON è JSON valido — in tal caso va trattata
/// come assente (non come un errore fatale "indice malformato" da
/// propagare).
fn ripiega_su_cache(percorso_cache: &Path, messaggio_errore: &str) -> Result<EsitoElenco, String> {
    let dalla_cache = std::fs::read_to_string(percorso_cache)
        .ok()
        .and_then(|testo| analizza_indice(&testo).ok());
    match dalla_cache {
        Some(pacchetti) => Ok(EsitoElenco {
            pacchetti,
            // "Stantia" solo se la cache usata è realmente oltre il TTL: con
            // `forza=true` e rete irraggiungibile, una cache ancora fresca
            // non va etichettata come stantia.
            stantia: !cache_fresca(percorso_cache),
        }),
        None => Err(format!(
            "Impossibile raggiungere Typst Universe e nessuna cache locale disponibile: {messaggio_errore}"
        )),
    }
}

/// Percorso su disco della cache dell'indice.
fn percorso_cache_indice() -> Result<PathBuf, String> {
    dirs::cache_dir()
        .map(|base| {
            base.join(crate::NOME_CARTELLA_DATI)
                .join("universe-index.json")
        })
        .ok_or_else(|| "impossibile determinare la cartella di cache dell'OS".to_string())
}

/// Vero se la cache esiste ed è stata modificata entro il TTL.
fn cache_fresca(percorso: &Path) -> bool {
    let Ok(metadati) = std::fs::metadata(percorso) else {
        return false;
    };
    let Ok(modificato) = metadati.modified() else {
        return false;
    };
    SystemTime::now()
        .duration_since(modificato)
        .is_ok_and(|eta| eta < TTL_CACHE)
}

/// Costruisce l'agent HTTP con TLS di sistema e proxy da ambiente, partendo
/// da `builder` (user agent e timeout scelti dal chiamante).
///
/// Il default di `ureq` (rustls + radici Mozilla incorporate) non conosce le CA
/// aziendali installate nello store di Windows e fallisce con `UnknownIssuer`
/// dietro ispezione TLS. Qui si usa `native-tls` (store di sistema) e il proxy
/// da variabili d'ambiente, come il `SystemDownloader` di typst-kit.
///
/// Funzione senza I/O di rete: testabile in isolamento.
// Derivato da typst-kit src/downloader.rs (3ae52774b48987fc78a72ff483068cacc28e46c2), licenza Apache-2.0 — Copyright Typst contributors
fn costruisci_agent(url: &str, mut builder: ureq::AgentBuilder) -> Result<ureq::Agent, String> {
    if let Some(proxy) = env_proxy::for_url_str(url)
        .to_url()
        .and_then(|u| ureq::Proxy::new(u).ok())
    {
        builder = builder.proxy(proxy);
    }

    let connettore = native_tls::TlsConnector::builder()
        .build()
        .map_err(|e| format!("inizializzazione TLS di sistema fallita: {e}"))?;
    Ok(builder
        .tls_connector(std::sync::Arc::new(connettore))
        .build())
}

/// Scarica il testo grezzo dell'indice via HTTP (ureq, sincrono).
///
/// Legge il corpo dal `Read` grezzo (`into_reader`) invece di usare
/// `Response::into_string`, che in `ureq` 2.x cappa la lettura a ~10 MiB: un
/// indice reale più grande farebbe fallire silenziosamente il parse e
/// degradare sempre su cache/errore. Il limite qui (`LIMITE_DOWNLOAD_INDICE`)
/// è deliberatamente ampio, solo a difesa da una risposta abnorme o senza
/// `Content-Length`.
fn scarica_indice() -> Result<String, String> {
    scarica_indice_da(URL_INDICE)
}

/// Come [`scarica_indice`], da un `url` qualunque: i test lo puntano a un
/// server finto su 127.0.0.1 per leggere la richiesta grezza (A5).
fn scarica_indice_da(url: &str) -> Result<String, String> {
    use std::io::Read;

    let builder = ureq::AgentBuilder::new().user_agent(crate::AGENTE_UTENTE);
    let risposta = costruisci_agent(url, builder)?
        .get(url)
        .timeout(Duration::from_secs(15))
        .call()
        .map_err(|e| e.to_string())?;

    let mut testo = String::new();
    risposta
        .into_reader()
        .take(LIMITE_DOWNLOAD_INDICE)
        .read_to_string(&mut testo)
        .map_err(|e| e.to_string())?;
    Ok(testo)
}

/// Attesa massima per aprire la connessione TCP (anche verso il proxy).
const TIMEOUT_CONNESSIONE_PACCHETTI: Duration = Duration::from_secs(10);
/// Attesa massima di **ogni** lettura dal socket (intestazioni e corpo): un
/// proxy che accetta la connessione e poi tace fa fallire il download dopo
/// questo tempo, invece di bloccare per sempre la compilazione (A2).
const TIMEOUT_LETTURA_PACCHETTI: Duration = Duration::from_secs(30);
/// Attesa massima di ogni scrittura sul socket (invio della richiesta).
const TIMEOUT_SCRITTURA_PACCHETTI: Duration = Duration::from_secs(30);
/// Byte massimi del corpo scaricato (archivio compresso o indice), PEN-002.
/// Lo stesso valore di `LIMITE_DOWNLOAD_INDICE`: oggi i pacchetti di Typst
/// Universe pesano pochi MiB.
const MAX_BYTE_SCARICATI: u64 = 64 * 1024 * 1024;
/// Capacità iniziale massima del buffer del download. `Content-Length` arriva
/// dalla rete: oltre questo valore è solo un suggerimento ignorato (un valore
/// enorme farebbe abortire il processo nell'allocazione).
const CAPACITA_INIZIALE_DOWNLOAD: usize = 1024 * 1024;
/// Byte massimi dell'archivio `.tar` decompresso di un pacchetto (PEN-002).
const MAX_BYTE_ESTRATTI: u64 = 256 * 1024 * 1024;
/// Voci massime (file e cartelle) nell'archivio di un pacchetto (PEN-002).
const MAX_VOCI_ARCHIVIO: usize = 20_000;

/// Downloader dei pacchetti `@preview` (archivi e indice) con timeout finiti.
///
/// Sostituisce `typst_kit::downloader::SystemDownloader`, il cui agent `ureq`
/// non ha timeout di lettura né di scrittura: un server muto bloccava il
/// download per sempre (quando la compilazione scaricava ancora, con lei
/// `compila`, `completa`, `tooltip`, ...). Oggi lo usano solo i gesti
/// espliciti (`installa`, `installa_mancanti`, `nuovo_da_template`). Stesso TLS di sistema, stesso proxy da ambiente, stesso User-Agent
/// e stessa conversione del `404` in `NotFound` del `SystemDownloader`.
/// In più (PEN-002) `download` ha un tetto sui byte scaricati e controlla
/// l'archivio prima che typst-kit lo estragga (vedi [`verifica_archivio`]).
/// Non c'è verifica di hash: il registro di Typst Universe non li pubblica.
///
/// semplificazione: niente timeout totale. In `ureq` 2.x il timeout totale
/// prevale su quelli di lettura e scrittura, quindi un server muto
/// bloccherebbe fino al totale. Un server che manda un byte ogni 29 s resta
/// illimitato → spostare il download fuori dal lock del `World` (task C4).
pub(crate) struct DownloaderPacchetti {
    connessione: Duration,
    lettura: Duration,
    scrittura: Duration,
    /// Tetti di PEN-002: campi (non costanti) per provarli nei test con
    /// valori piccoli.
    max_byte_scaricati: u64,
    max_byte_estratti: u64,
    max_voci: usize,
}

impl Default for DownloaderPacchetti {
    fn default() -> Self {
        Self {
            connessione: TIMEOUT_CONNESSIONE_PACCHETTI,
            lettura: TIMEOUT_LETTURA_PACCHETTI,
            scrittura: TIMEOUT_SCRITTURA_PACCHETTI,
            max_byte_scaricati: MAX_BYTE_SCARICATI,
            max_byte_estratti: MAX_BYTE_ESTRATTI,
            max_voci: MAX_VOCI_ARCHIVIO,
        }
    }
}

// Derivato da typst-kit src/downloader.rs (3ae52774b48987fc78a72ff483068cacc28e46c2), licenza Apache-2.0 — Copyright Typst contributors
impl Downloader for DownloaderPacchetti {
    fn stream(&self, _: &dyn Any, url: &str) -> io::Result<(Option<usize>, Box<dyn io::Read>)> {
        let builder = ureq::AgentBuilder::new()
            .user_agent(crate::AGENTE_UTENTE)
            .timeout_connect(self.connessione)
            .timeout_read(self.lettura)
            .timeout_write(self.scrittura);
        let risposta = costruisci_agent(url, builder)
            .map_err(io::Error::other)?
            .get(url)
            .call()
            .map_err(|errore| match errore {
                // typst-kit distingue «pacchetto inesistente» da questo `NotFound`.
                ureq::Error::Status(404, _) => io::Error::new(io::ErrorKind::NotFound, errore),
                errore => io::Error::other(errore),
            })?;
        let lunghezza = risposta
            .header("Content-Length")
            .and_then(|valore| valore.parse().ok());
        Ok((lunghezza, risposta.into_reader()))
    }

    /// Scarica il corpo intero con i tetti di PEN-002. typst-kit chiama questo
    /// metodo per l'indice e per gli archivi, poi estrae da solo i byte
    /// restituiti: il controllo dell'archivio va fatto qui, prima di
    /// restituirli, perché dopo non c'è un altro aggancio.
    fn download(&self, chiave: &dyn Any, url: &str) -> io::Result<Vec<u8>> {
        use std::io::Read as _;
        // PEN-004: l'argomento di `import` è un'espressione, quindi il nome
        // del pacchetto (che typst-kit mette nell'URL) può portare dati del
        // documento. Si scarica solo un nome di Typst Universe (`[a-z0-9-]+`),
        // prima di qualunque richiesta. La versione è già tre interi
        // (`PackageVersion`). Mai `ErrorKind::NotFound`: typst-kit
        // scaricherebbe l'indice.
        // Un dato in esadecimale resta un nome valido: per questo la
        // compilazione non scarica (`DownloaderAssente`) e i gesti espliciti
        // installano solo gli import letterali.
        if let Some(spec) = chiave.downcast_ref::<PackageSpec>() {
            valida_nome(&spec.name).map_err(io::Error::other)?;
        }
        let (suggerita, lettore) = self.stream(chiave, url)?;
        // `Content-Length` arriva dalla rete: vale solo fino a un valore piccolo.
        let mut dati = Vec::with_capacity(suggerita.unwrap_or(0).min(CAPACITA_INIZIALE_DOWNLOAD));
        lettore
            .take(self.max_byte_scaricati.saturating_add(1))
            .read_to_end(&mut dati)?;
        // Mai `ErrorKind::NotFound` qui: typst-kit lo legge come «pacchetto inesistente».
        if dati.len() as u64 > self.max_byte_scaricati {
            return Err(io::Error::other(format!(
                "download interrotto: '{url}' supera il tetto di {}",
                in_mib(self.max_byte_scaricati)
            )));
        }
        // typst-kit passa come chiave il `PackageSpec` per gli archivi e una
        // stringa per l'indice.
        if chiave.is::<PackageSpec>() {
            verifica_archivio(&dati, self.max_byte_estratti, self.max_voci)?;
        }
        Ok(dati)
    }
}

/// Downloader della compilazione: non scarica mai (PEN-004, decisione
/// 2026-12-09). Un `@preview` assente da cartella dati e cache diventa un
/// errore che dice come installarlo. Il download parte solo da un gesto
/// esplicito ([`installa`], [`installa_mancanti`], [`nuovo_da_template`]),
/// con [`DownloaderPacchetti`] e solo per nomi letterali.
/// Mai `ErrorKind::NotFound`: typst-kit scaricherebbe l'indice.
pub(crate) struct DownloaderAssente;

impl Downloader for DownloaderAssente {
    fn stream(&self, chiave: &dyn Any, _: &str) -> io::Result<(Option<usize>, Box<dyn io::Read>)> {
        let motivo = match chiave.downcast_ref::<PackageSpec>() {
            Some(spec) => format!(
                "il pacchetto {spec} non è installato. Usa «Installa i pacchetti mancanti \
                 del documento» (palette) o «Inserisci» in una scheda Strumenti."
            ),
            None => "la compilazione non scarica dalla rete".to_string(),
        };
        Err(io::Error::other(motivo))
    }

    fn download(&self, chiave: &dyn Any, url: &str) -> io::Result<Vec<u8>> {
        self.stream(chiave, url).map(|_| Vec::new())
    }
}

/// Dimensione in MiB per i messaggi d'errore.
fn in_mib(byte: u64) -> String {
    format!("{:.1} MiB", byte as f64 / (1024.0 * 1024.0))
}

/// Controlla l'archivio `.tar.gz` di un pacchetto senza scrivere nulla:
/// byte decompressi al massimo `max_byte`, voci al massimo `max_voci`, nessuna
/// voce GNU sparse, solo file regolari e cartelle (nessun collegamento).
/// typst-kit poi decomprime gli stessi byte con lo stesso
/// decoder, quindi l'estrazione su disco resta entro gli stessi tetti.
///
/// semplificazione: l'archivio si decomprime tre volte (due qui, una in
/// typst-kit). Il costo è CPU ed è limitato da `max_byte` → un solo passaggio
/// richiederebbe di estrarre al posto di typst-kit.
fn verifica_archivio(dati: &[u8], max_byte: u64, max_voci: usize) -> io::Result<()> {
    use std::io::Read as _;
    let rifiuto = |motivo: String| io::Error::other(format!("pacchetto rifiutato: {motivo}"));

    // Byte decompressi: la lettura si ferma a `max_byte + 1`, anche con una bomba.
    let decompressi = io::copy(
        &mut flate2::read::GzDecoder::new(dati).take(max_byte.saturating_add(1)),
        &mut io::sink(),
    )?;
    if decompressi > max_byte {
        return Err(rifiuto(format!(
            "l'archivio decompresso supera il tetto di {}",
            in_mib(max_byte)
        )));
    }

    // Voci: le stesse che `unpack` di typst-kit scriverà su disco.
    let mut archivio = tar::Archive::new(flate2::read::GzDecoder::new(dati));
    for (indice, voce) in archivio.entries()?.enumerate() {
        let voce = voce?;
        if indice >= max_voci {
            return Err(rifiuto(format!(
                "l'archivio contiene più di {max_voci} voci"
            )));
        }
        // Una voce sparse diventa su disco un file grande quanto dichiara,
        // con pochi byte di flusso: aggirerebbe il tetto qui sopra.
        let tipo = voce.header().entry_type();
        if tipo.is_gnu_sparse() {
            return Err(rifiuto("l'archivio contiene una voce sparse".into()));
        }
        // DIF-001: `unpack` crea i collegamenti simbolici senza controllare la
        // destinazione, e typst-kit li segue leggendo file fuori dal pacchetto.
        // Si ammettono solo file regolari e cartelle, più le intestazioni PAX
        // e GNU (nomi lunghi) che `unpack` salta senza scrivere nulla.
        let ammesso = tipo.is_file()
            || tipo.is_dir()
            || tipo.is_pax_global_extensions()
            || tipo.is_pax_local_extensions()
            || tipo.is_gnu_longname()
            || tipo.is_gnu_longlink();
        if !ammesso {
            let cosa = if tipo.is_symlink() {
                "un collegamento simbolico"
            } else if tipo.is_hard_link() {
                "un collegamento fisico"
            } else {
                "una voce speciale"
            };
            return Err(rifiuto(format!(
                "l'archivio contiene {cosa}: sono ammessi solo file e cartelle"
            )));
        }
    }
    Ok(())
}

/// Voce grezza dell'indice: solo i campi che ci servono, con parsing
/// tollerante voce-per-voce (una voce non deserializzabile viene scartata,
/// non blocca l'analisi delle altre).
#[derive(Debug, Deserialize)]
struct VoceIndiceGrezza {
    name: String,
    version: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    license: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(default)]
    repository: Option<String>,
    /// Presenza (non-null) ⇒ il pacchetto è un template. Il contenuto esatto
    /// non ci serve qui: solo il flag `e_template` verso il frontend.
    #[serde(default)]
    template: Option<serde_json::Value>,
}

/// Analizza il testo JSON dell'indice: parsing tollerante voce-per-voce,
/// validazione nome/versione, raggruppamento per nome tenendo la versione
/// massima. Pura (nessun I/O): testabile con un fixture JSON in memoria.
fn analizza_indice(testo: &str) -> Result<Vec<PacchettoInfo>, String> {
    let grezzo: Vec<serde_json::Value> =
        serde_json::from_str(testo).map_err(|e| format!("indice malformato: {e}"))?;

    let mut per_nome: HashMap<String, (PackageVersion, VoceIndiceGrezza)> = HashMap::new();
    for valore in grezzo {
        let Ok(voce) = serde_json::from_value::<VoceIndiceGrezza>(valore) else {
            continue;
        };
        if valida_nome(&voce.name).is_err() {
            continue;
        }
        let Ok(versione) = valida_versione(&voce.version) else {
            continue;
        };

        match per_nome.get(&voce.name) {
            Some((esistente, _)) if *esistente >= versione => {}
            _ => {
                per_nome.insert(voce.name.clone(), (versione, voce));
            }
        }
    }

    let mut pacchetti: Vec<PacchettoInfo> = per_nome
        .into_values()
        .map(|(versione, voce)| PacchettoInfo {
            nome: voce.name,
            versione: versione.to_string(),
            descrizione: voce.description.unwrap_or_default(),
            autori: voce.authors,
            licenza: voce.license,
            categorie: voce.categories,
            parole_chiave: voce.keywords,
            repository: voce.repository,
            e_template: voce.template.is_some(),
        })
        .collect();

    pacchetti.sort_by(|a, b| a.nome.cmp(&b.nome));
    Ok(pacchetti)
}

// ---------------------------------------------------------------------
// Installazione (pre-download nella cache @preview)
// ---------------------------------------------------------------------

/// Pre-scarica un pacchetto `@preview` nella cache standard, senza toccare
/// il `World`.
///
/// Dopo l'ottenimento svuota la cache `comemo` (come `pubblica_local`,
/// F4-004), ma non è questo a far vedere il pacchetto: l'errore di una
/// compilazione tentata prima dell'installazione resta nel `FileStore`
/// dell'`EditorWorld`, e `EditorWorld::compila` lo toglie resettando il
/// magazzino dopo un errore di caricamento (A1).
pub fn installa(nome: &str, versione: &str) -> Result<(), String> {
    valida_nome(nome)?;
    let versione = valida_versione(versione)?;
    let spec = PackageSpec {
        namespace: "preview".into(),
        name: nome.into(),
        version: versione,
    };
    let esito = ottieni_con_dipendenze(&crea_system_packages(), &spec);
    // Anche dopo un errore su una dipendenza: i pacchetti ottenuti sono su disco.
    crate::invalida_cache();
    esito.map(|_| ())
}

/// Pacchetti al massimo in una installazione, dipendenze comprese.
const MAX_PACCHETTI_INSTALLAZIONE: usize = 64;
/// Profondità massima di una dipendenza (il pacchetto richiesto ha profondità 0).
const MAX_PROFONDITA_DIPENDENZE: usize = 8;

/// Ottiene `spec` (versione esatta) con `obtain` e poi, in ampiezza, le sue
/// dipendenze: gli `#import "@preview/nome:versione"` letterali nei file
/// `.typ` di ogni pacchetto estratto, nella versione scritta nell'import.
/// Restituisce la cartella del pacchetto `spec`.
///
/// Serve perché la compilazione non scarica più da sola (decisione
/// 2026-12-09): un pacchetto installato senza le sue dipendenze non
/// compilerebbe. Ogni pacchetto si ottiene una volta sola (cicli compresi),
/// al massimo [`MAX_PACCHETTI_INSTALLAZIONE`] in tutto e fino alla profondità
/// [`MAX_PROFONDITA_DIPENDENZE`]. Oltre un tetto è un errore, non un taglio
/// silenzioso. L'errore su una dipendenza nomina la dipendenza e chi la
/// importa; i pacchetti già ottenuti restano nella cache.
///
/// semplificazione: si vedono solo gli import con la stringa letterale; un
/// import costruito con un'espressione resta senza dipendenza → lo segnalerà
/// la compilazione con «pacchetto non installato».
fn ottieni_con_dipendenze(
    pacchetti: &SystemPackages,
    spec: &PackageSpec,
) -> Result<PathBuf, String> {
    let radice = pacchetti
        .obtain(spec)
        .map_err(|e| e.to_string())?
        .path()
        .to_path_buf();
    let mut visti = HashSet::from([spec.clone()]);
    let mut coda = VecDeque::from([(spec.clone(), radice.clone(), 0usize)]);
    while let Some((pacchetto, cartella, profondita)) = coda.pop_front() {
        for (nome, versione) in import_preview_in_cartella(&cartella)? {
            let dipendenza = PackageSpec {
                namespace: "preview".into(),
                name: nome.as_str().into(),
                version: versione,
            };
            if visti.contains(&dipendenza) {
                continue;
            }
            let errore = |motivo: String| {
                format!("dipendenza '{dipendenza}' richiesta da '{pacchetto}': {motivo}")
            };
            valida_nome(&nome).map_err(errore)?;
            if profondita + 1 > MAX_PROFONDITA_DIPENDENZE {
                return Err(errore(format!(
                    "oltre la profondità massima di {MAX_PROFONDITA_DIPENDENZE}"
                )));
            }
            if visti.len() >= MAX_PACCHETTI_INSTALLAZIONE {
                return Err(errore(format!(
                    "l'installazione supera il tetto di {MAX_PACCHETTI_INSTALLAZIONE} pacchetti"
                )));
            }
            let cartella_dipendenza = pacchetti
                .obtain(&dipendenza)
                .map_err(|e| errore(e.to_string()))?
                .path()
                .to_path_buf();
            visti.insert(dipendenza.clone());
            coda.push_back((dipendenza, cartella_dipendenza, profondita + 1));
        }
    }
    Ok(radice)
}

/// Gli import `@preview` letterali di tutti i file `.typ` sotto `cartella`
/// (sottocartelle comprese). I collegamenti simbolici non si seguono.
fn import_preview_in_cartella(cartella: &Path) -> Result<Vec<(String, PackageVersion)>, String> {
    let errore = |percorso: &Path, e: io::Error| {
        format!("lettura del pacchetto in '{}': {e}", percorso.display())
    };
    let mut trovati = Vec::new();
    let mut da_visitare = vec![cartella.to_path_buf()];
    while let Some(attuale) = da_visitare.pop() {
        for voce in std::fs::read_dir(&attuale).map_err(|e| errore(&attuale, e))? {
            let voce = voce.map_err(|e| errore(&attuale, e))?;
            let percorso = voce.path();
            // `DirEntry::file_type` non segue i collegamenti simbolici.
            let tipo = voce.file_type().map_err(|e| errore(&percorso, e))?;
            if tipo.is_dir() {
                da_visitare.push(percorso);
            } else if tipo.is_file() && percorso.extension().is_some_and(|e| e == "typ") {
                let testo = std::fs::read_to_string(&percorso).map_err(|e| errore(&percorso, e))?;
                trovati.extend(import_preview_da_sorgente(&testo));
            }
        }
    }
    Ok(trovati)
}

/// Esito di [`installa_mancanti`]: pacchetti `@preview/nome:versione` del
/// documento scaricati ora e quelli che erano già presenti.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct EsitoMancanti {
    pub installati: Vec<String>,
    pub gia_presenti: Vec<String>,
}

/// Installa i pacchetti `@preview` importati da `sorgente` che non sono ancora
/// nella cache, con le loro dipendenze. Gesto esplicito dell'utente: la
/// compilazione non scarica (decisione 2026-12-09).
///
/// Come [`installa`], svuota la cache `comemo` anche dopo un errore: i
/// pacchetti ottenuti prima dell'errore sono su disco.
pub fn installa_mancanti(sorgente: &str) -> Result<EsitoMancanti, String> {
    let esito = installa_mancanti_con(&crea_system_packages(), sorgente);
    crate::invalida_cache();
    esito
}

/// Cuore testabile di [`installa_mancanti`]: `pacchetti` esplicito.
///
/// Solo gli import con la stringa letterale (PEN-004): un import costruito
/// con un'espressione può portare dati del documento nell'URL e non si
/// installa mai. Tutti i nomi passano da `valida_nome` prima di qualunque
/// richiesta. Un pacchetto già presente (cartella dati o cache, lo stesso
/// ordine di `SystemPackages::obtain`) non si scarica di nuovo, ma passa
/// comunque da `ottieni_con_dipendenze`: un pacchetto scaricato in passato
/// dalla compilazione può non avere le sue dipendenze, che si scaricano ora.
///
/// semplificazione: si guarda solo `sorgente`, non i file `.typ` del progetto
/// che importa o include → seguire gli `#import`/`#include` locali letterali.
fn installa_mancanti_con(
    pacchetti: &SystemPackages,
    sorgente: &str,
) -> Result<EsitoMancanti, String> {
    let mut richiesti: Vec<PackageSpec> = Vec::new();
    for (nome, versione) in import_preview_da_sorgente(sorgente) {
        let spec = PackageSpec {
            namespace: "preview".into(),
            name: nome.as_str().into(),
            version: versione,
        };
        if richiesti.contains(&spec) {
            continue;
        }
        valida_nome(&nome).map_err(|e| format!("pacchetto '{spec}': {e}"))?;
        richiesti.push(spec);
    }
    let mut esito = EsitoMancanti::default();
    for spec in richiesti {
        let presente = pacchetti.data().and_then(|d| d.obtain(&spec)).is_some()
            || pacchetti.cache().and_then(|c| c.obtain(&spec)).is_some();
        ottieni_con_dipendenze(pacchetti, &spec)
            .map_err(|e| format!("installazione di '{spec}': {e}"))?;
        if presente {
            esito.gia_presenti.push(spec.to_string());
        } else {
            esito.installati.push(spec.to_string());
        }
    }
    Ok(esito)
}

// ---------------------------------------------------------------------
// 3.3 — "Nuovo da template"
// ---------------------------------------------------------------------

/// Crea un nuovo progetto in `destinazione/{nome}` copiando i file del
/// template dichiarato dal pacchetto `@preview/{nome}:{versione}`.
pub fn nuovo_da_template(
    nome: &str,
    versione: &str,
    destinazione: &Path,
) -> Result<ProgettoCreato, String> {
    valida_nome(nome)?;
    let versione_valida = valida_versione(versione)?;
    let spec = PackageSpec {
        namespace: "preview".into(),
        name: nome.into(),
        version: versione_valida,
    };

    let radice_pacchetto = ottieni_con_dipendenze(&crea_system_packages(), &spec)?;

    let testo_manifesto = std::fs::read_to_string(radice_pacchetto.join("typst.toml"))
        .map_err(|e| format!("'typst.toml' del pacchetto '{nome}' non leggibile: {e}"))?;
    let manifesto: PackageManifest = toml::from_str(&testo_manifesto)
        .map_err(|e| format!("'typst.toml' del pacchetto '{nome}' non valido: {e}"))?;
    let template = manifesto
        .template
        .ok_or_else(|| format!("il pacchetto '{nome}' non è un template"))?;

    // Percorsi del manifesto validati come relativi "puliti" (niente `..`).
    let vpath_dir = VirtualPath::new(template.path.as_str())
        .map_err(|e| format!("percorso template non valido '{}': {e}", template.path))?;
    let vpath_entrypoint = VirtualPath::new(template.entrypoint.as_str()).map_err(|e| {
        format!(
            "entrypoint template non valido '{}': {e}",
            template.entrypoint
        )
    })?;

    let dir_sorgente = vpath_dir
        .realize(&radice_pacchetto)
        .map_err(|e| format!("percorso template non valido '{}': {e}", template.path))?;
    if !dir_sorgente.is_dir() {
        return Err(format!(
            "il pacchetto '{nome}' non contiene la cartella template '{}'",
            template.path
        ));
    }

    let dir_progetto = destinazione.join(nome);
    let entrypoint = crea_progetto_da_cartella(
        &dir_sorgente,
        &dir_progetto,
        &vpath_entrypoint,
        template.entrypoint.as_str(),
    )?;

    Ok(ProgettoCreato {
        dir_progetto,
        entrypoint,
    })
}

/// Crea `dir_progetto` (che non deve esistere) copiandoci `dir_sorgente` e
/// verifica che l'entrypoint dichiarato esista; restituisce il suo percorso.
///
/// Se la copia o la verifica falliscono la cartella appena creata viene
/// **rimossa** (solo se l'ha creata questa chiamata): altrimenti un secondo
/// tentativo fallirebbe con «impossibile creare» su una cartella a metà.
fn crea_progetto_da_cartella(
    dir_sorgente: &Path,
    dir_progetto: &Path,
    vpath_entrypoint: &VirtualPath,
    entrypoint_dichiarato: &str,
) -> Result<PathBuf, String> {
    std::fs::create_dir(dir_progetto)
        .map_err(|e| format!("impossibile creare '{}': {e}", dir_progetto.display()))?;
    let esito = (|| -> Result<PathBuf, String> {
        copia_ricorsiva(dir_sorgente, dir_progetto)
            .map_err(|e| format!("copia del template fallita: {e}"))?;
        let entrypoint = vpath_entrypoint.realize(dir_progetto).map_err(|e| {
            format!("entrypoint template non valido '{entrypoint_dichiarato}': {e}")
        })?;
        if !entrypoint.is_file() {
            return Err(format!(
                "il template dichiara l'entrypoint '{entrypoint_dichiarato}', ma il file non esiste dopo la copia"
            ));
        }
        Ok(entrypoint)
    })();
    if esito.is_err() {
        if let Err(e) = std::fs::remove_dir_all(dir_progetto) {
            eprintln!(
                "Cartella parziale '{}' non rimossa: {e}",
                dir_progetto.display()
            );
        }
    }
    esito
}

/// Copia ricorsivamente `sorgente` in `destinazione`, saltando i symlink
/// (evita traversal e cicli tramite link che puntano fuori dal pacchetto).
fn copia_ricorsiva(sorgente: &Path, destinazione: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(destinazione)?;
    for voce in std::fs::read_dir(sorgente)? {
        let voce = voce?;
        let tipo = voce.file_type()?;
        let percorso_sorgente = voce.path();
        let percorso_dest = destinazione.join(voce.file_name());
        if tipo.is_symlink() {
            continue;
        } else if tipo.is_dir() {
            copia_ricorsiva(&percorso_sorgente, &percorso_dest)?;
        } else if tipo.is_file() {
            std::fs::copy(&percorso_sorgente, &percorso_dest)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------
// Fase 4 — pubblicazione @local
// ---------------------------------------------------------------------

/// Soglia di età oltre la quale una cartella `.tmp-`/`.old-` è considerata
/// un residuo orfano (di un crash passato) invece che l'appoggio vivo di una
/// pubblicazione concorrente. Ampia di proposito: una pubblicazione, anche
/// lenta, si conclude in secondi, non ore.
const SOGLIA_RESIDUI_ORFANI: Duration = Duration::from_secs(60 * 60);

/// Ripulisce eventuali cartelle di appoggio orfane (prefisso `.tmp-` o
/// `.old-`) nella cartella di un pacchetto: residui possibili di un crash
/// durante una pubblicazione precedente, a metà fra la creazione della
/// temporanea e la sua rimozione.
///
/// Rimuove un residuo **solo se il suo tempo di modifica è più vecchio di
/// [`SOGLIA_RESIDUI_ORFANI`]**: una pubblicazione concorrente dello stesso
/// pacchetto, ancora in volo, crea cartelle con lo stesso schema di nome
/// (`.tmp-{versione}-{univoco}` / `.old-{versione}-{univoco}`), ma fresche
/// (secondi, non ore). Cancellarle a prescindere dall'età — come faceva una
/// versione precedente di questa funzione — è un hazard: il `rename` finale
/// di quell'altra pubblicazione troverebbe la cartella già sparita e
/// fallirebbe, lasciando la versione assente. Un vero residuo di crash è
/// invece vecchio quanto il crash stesso, quindi ben oltre la soglia.
///
/// Best-effort in ogni sua parte: qualunque errore nel leggere metadati o
/// mtime, o un mtime nel futuro (clock skew, per cui `duration_since`
/// fallisce), fa saltare quel residuo senza cancellarlo e senza propagare
/// l'errore — la pulizia è una comodità, non deve mai far fallire la
/// pubblicazione corrente.
fn pulisci_residui_orfani(cartella_nome: &Path) {
    let Ok(voci) = std::fs::read_dir(cartella_nome) else {
        return;
    };
    let adesso = SystemTime::now();
    for voce in voci.flatten() {
        let nome_voce = voce.file_name();
        let nome_voce = nome_voce.to_string_lossy();
        if !nome_voce.starts_with(".tmp-") && !nome_voce.starts_with(".old-") {
            continue;
        }
        let Ok(metadati) = voce.metadata() else {
            continue;
        };
        let Ok(modificato) = metadati.modified() else {
            continue;
        };
        if residuo_e_da_rimuovere(modificato, adesso) {
            let _ = std::fs::remove_dir_all(voce.path());
        }
    }
}

/// Logica pura (isolata per testabilità) della decisione "questo residuo va
/// rimosso?": sì solo se la sua età rispetto ad `adesso` è pari o superiore a
/// [`SOGLIA_RESIDUI_ORFANI`]. Qualunque anomalia nel calcolo dell'età —
/// incluso un `modificato` nel futuro rispetto ad `adesso` per clock skew,
/// per cui `duration_since` fallisce — fa propendere per **non** rimuovere:
/// nel dubbio si preserva il residuo (al più si accumula, ma non si rischia
/// di cancellare l'appoggio di una pubblicazione concorrente in corso).
fn residuo_e_da_rimuovere(modificato: SystemTime, adesso: SystemTime) -> bool {
    match adesso.duration_since(modificato) {
        Ok(eta) => eta >= SOGLIA_RESIDUI_ORFANI,
        Err(_) => false,
    }
}

/// Pubblica `contenuto` come pacchetto `{base}/{nome}/{versione}/` (struttura
/// standard di una radice `@local`), con scrittura **atomica**.
///
/// Pura rispetto alla directory di base: testabile senza toccare la data dir
/// reale dell'utente (vedi [`pubblica_local`], che calcola `base`).
fn pubblica_in(
    base: &Path,
    nome: &str,
    versione: &str,
    contenuto: &str,
) -> Result<PathBuf, String> {
    valida_nome(nome)?;
    let versione_valida = valida_versione(versione)?;
    if contenuto.len() > LIMITE_PUBBLICAZIONE {
        return Err(format!(
            "documento troppo grande per la pubblicazione locale (limite {} MiB)",
            LIMITE_PUBBLICAZIONE / (1024 * 1024)
        ));
    }

    let mut manifesto = PackageManifest::new(PackageInfo::new(nome, versione_valida, "lib.typ"));
    manifesto.package.compiler = Some(
        VERSIONE_COMPILATORE
            .parse::<VersionBound>()
            .map_err(|e| format!("versione compilatore interna non valida: {e}"))?,
    );
    let toml_manifesto = toml::to_string_pretty(&manifesto)
        .map_err(|e| format!("generazione di 'typst.toml' fallita: {e}"))?;

    // Percorso su disco costruito dalla versione **normalizzata**
    // (`versione_valida.to_string()`), non dalla stringa grezza in ingresso:
    // Typst risolve `@local/{nome}:{versione}` cercando la cartella con la
    // forma normalizzata (es. `1.0.0`), quindi una versione grezza non
    // canonica (es. `01.0.0`) finirebbe in una cartella (`.../01.0.0/`) che
    // il compilatore non troverebbe mai, con un `NotFound` silenzioso.
    let versione_normalizzata = versione_valida.to_string();
    let cartella_nome = base.join(nome);
    let dir_pacchetto = cartella_nome.join(&versione_normalizzata);
    std::fs::create_dir_all(&cartella_nome)
        .map_err(|e| format!("impossibile creare '{}': {e}", cartella_nome.display()))?;

    // Pulizia di eventuali cartelle di appoggio orfane (`.tmp-*`/`.old-*`)
    // lasciate da un crash durante una pubblicazione precedente. Rimuove solo
    // i residui più vecchi di `SOGLIA_RESIDUI_ORFANI`: una pubblicazione
    // concorrente dello stesso pacchetto, ancora in volo, ha le proprie
    // cartelle di appoggio fresche (vedi doc di `pulisci_residui_orfani`) e
    // non va toccata. Best-effort e non strettamente necessaria per la
    // correttezza di QUESTA esecuzione (la cartella di appoggio qui sotto è
    // resa univoca da `univoco`, quindi non collide mai con un residuo), ma
    // evita che simili residui si accumulino indefinitamente nella cartella
    // del pacchetto.
    pulisci_residui_orfani(&cartella_nome);

    // Scrittura atomica: prepara i file in una cartella temporanea accanto
    // alla destinazione finale, poi la scambia con un `rename`. Se la
    // versione era già stata pubblicata, viene sostituita per intero (mai
    // modificata sul posto): una ripubblicazione dopo una modifica non lascia
    // mai un pacchetto a metà scritto.
    //
    // Il nome della cartella temporanea include, oltre al PID, i nanosecondi
    // correnti: il solo PID potrebbe ripresentarsi (riuso da parte dell'OS)
    // e collidere con un residuo lasciato da un crash precedente.
    let univoco = crate::suffisso_univoco();
    let temporanea = cartella_nome.join(format!(".tmp-{versione_normalizzata}-{univoco}"));
    let vecchia_da_parte = cartella_nome.join(format!(".old-{versione_normalizzata}-{univoco}"));

    let esito = (|| -> std::io::Result<()> {
        // Pulizia difensiva di un eventuale residuo con lo stesso nome
        // (in pratica escluso dal componente temporale, ma innocuo da fare).
        let _ = std::fs::remove_dir_all(&temporanea);
        std::fs::create_dir_all(&temporanea)?;
        std::fs::write(temporanea.join("lib.typ"), contenuto.as_bytes())?;
        std::fs::write(temporanea.join("typst.toml"), toml_manifesto.as_bytes())?;

        if dir_pacchetto.exists() {
            // Scambio sicuro: la versione precedente viene spostata da parte
            // (mai cancellata prima che la nuova sia al sicuro sul posto
            // giusto), poi la nuova la sostituisce, e solo allora la vecchia
            // viene eliminata. Così un `rename` fallito non lascia MAI la
            // cartella del pacchetto vuota: nel caso peggiore resta la
            // versione precedente, mai "nessuna versione".
            //
            // **Limite noto**: fra i due `rename` c'è comunque una finestra
            // (piccola ma non nulla) in cui `dir_pacchetto` non esiste
            // affatto — su Windows non esiste un'operazione che sostituisca
            // atomicamente una directory con un'altra (a differenza del
            // rename-over-file POSIX). Il rischio residuo è quindi una
            // lettura concorrente che vede `NotFound` per un istante, non
            // corruzione o perdita di dati: se il secondo `rename` fallisce,
            // la versione precedente viene comunque ripristinata subito
            // sotto.
            std::fs::rename(&dir_pacchetto, &vecchia_da_parte)?;
            match std::fs::rename(&temporanea, &dir_pacchetto) {
                Ok(()) => {
                    let _ = std::fs::remove_dir_all(&vecchia_da_parte);
                    Ok(())
                }
                Err(errore) => {
                    // Ripristina la versione precedente: meglio la vecchia
                    // pubblicazione intatta che nessuna.
                    let _ = std::fs::rename(&vecchia_da_parte, &dir_pacchetto);
                    Err(errore)
                }
            }
        } else {
            std::fs::rename(&temporanea, &dir_pacchetto)
        }
    })();

    if esito.is_err() {
        let _ = std::fs::remove_dir_all(&temporanea);
    }
    esito.map_err(|e| format!("pubblicazione fallita: {e}"))?;

    Ok(dir_pacchetto)
}

/// Pubblica il documento corrente come pacchetto `@local` riutilizzabile,
/// nella data dir standard dell'OS (`dirs::data_dir()/typst/packages/local`):
/// la stessa radice che `typst-kit` risolve già per `@local`, quindi nessuna
/// modifica al `World` è necessaria per renderlo importabile.
pub fn pubblica_local(nome: &str, versione: &str, contenuto: &str) -> Result<PathBuf, String> {
    let base = dirs::data_dir()
        .map(|dir| dir.join("typst").join("packages").join("local"))
        .ok_or_else(|| "impossibile determinare la data dir dell'OS".to_string())?;
    pubblica_in(&base, nome, versione, contenuto)
}

// ---------------------------------------------------------------------
// Aggiornamenti dei pacchetti (F5-012)
// ---------------------------------------------------------------------

/// Un pacchetto `@preview` con una versione più recente nell'indice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AggiornamentoPacchetto {
    pub nome: String,
    /// Versione oggi installata (o importata dal documento).
    pub attuale: String,
    /// Ultima versione nell'indice di Typst Universe.
    pub ultima: String,
}

/// Esito di [`controlla_aggiornamenti`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct EsitoAggiornamenti {
    /// Pacchetti installati nella cache `@preview` con una versione più recente.
    pub installati: Vec<AggiornamentoPacchetto>,
    /// Import `@preview` del documento corrente non aggiornati.
    pub documento: Vec<AggiornamentoPacchetto>,
}

/// Ultima versione per nome nell'indice. Le versioni non valide si scartano;
/// il confronto è quello di `PackageVersion` (`Ord` su major, minor, patch:
/// nessun crate `semver`, D-016).
fn ultime_versioni(indice: &[PacchettoInfo]) -> HashMap<&str, PackageVersion> {
    let mut mappa: HashMap<&str, PackageVersion> = HashMap::new();
    for voce in indice {
        let Ok(versione) = valida_versione(&voce.versione) else {
            continue;
        };
        mappa
            .entry(voce.nome.as_str())
            .and_modify(|v| *v = (*v).max(versione))
            .or_insert(versione);
    }
    mappa
}

/// Ultima versione installata di ogni pacchetto `@preview` nella cache
/// `cache` (`<cache>/preview/<nome>/<versione>/`), ordinata per nome.
/// Usa `FsPackages::latest_version` di `typst-kit` (nessuna copia): le
/// cartelle che non sono nomi validi o senza versioni leggibili si ignorano.
fn installate_in(cache: &FsPackages) -> Vec<(String, PackageVersion)> {
    let mut trovate: Vec<(String, PackageVersion)> =
        std::fs::read_dir(cache.path().join("preview"))
            .into_iter()
            .flatten()
            .filter_map(|voce| voce.ok())
            .filter(|voce| voce.path().is_dir())
            .filter_map(|voce| {
                let nome = voce.file_name().to_string_lossy().into_owned();
                valida_nome(&nome).ok()?;
                let spec = VersionlessPackageSpec {
                    namespace: "preview".into(),
                    name: nome.as_str().into(),
                };
                Some((nome, cache.latest_version(&spec)?))
            })
            .collect();
    trovate.sort();
    trovate
}

/// Segnala i pacchetti la cui versione `(nome, versione)` è inferiore
/// all'ultima dell'indice. Pura: niente I/O. Ordinata per nome e versione,
/// senza duplicati; i pacchetti assenti dall'indice non si segnalano.
fn aggiornamenti_da(
    usati: &[(String, PackageVersion)],
    indice: &[PacchettoInfo],
) -> Vec<AggiornamentoPacchetto> {
    let ultime = ultime_versioni(indice);
    let mut esito: Vec<(String, PackageVersion, PackageVersion)> = usati
        .iter()
        .filter_map(|(nome, attuale)| {
            let ultima = *ultime.get(nome.as_str())?;
            (ultima > *attuale).then(|| (nome.clone(), *attuale, ultima))
        })
        .collect();
    esito.sort();
    esito.dedup();
    esito
        .into_iter()
        .map(|(nome, attuale, ultima)| AggiornamentoPacchetto {
            nome,
            attuale: attuale.to_string(),
            ultima: ultima.to_string(),
        })
        .collect()
}

// Derivato da tinymist crates/tinymist-query/src/package.rs (f3b00eb553d6b7a35b5d59cce529c8d0d774cfce), licenza Apache-2.0 — Copyright Myriad-Dreamin e contributori Tinymist
// `parse_package_import`: da un nodo stringa di un `#import` al `PackageSpec`.

/// Se `nodo` è la stringa-sorgente di un `#import "@ns/nome:versione"`,
/// restituisce lo spec del pacchetto.
fn import_di_pacchetto(nodo: &LinkedNode) -> Option<PackageSpec> {
    if !matches!(nodo.kind(), SyntaxKind::Str) {
        return None;
    }
    let import = nodo.parent()?.cast::<ast::ModuleImport>()?;
    let ast::Expr::Str(sorgente) = import.source() else {
        return None;
    };
    let testo = sorgente.get();
    if testo.starts_with('@') {
        testo.parse().ok()
    } else {
        None
    }
}

/// Pacchetti `@preview` importati dal sorgente Typst (visita dell'intero
/// albero sintattico, quindi anche gli import dentro blocchi di codice).
pub fn import_preview_da_sorgente(sorgente: &str) -> Vec<(String, PackageVersion)> {
    fn visita(nodo: &LinkedNode, fuori: &mut Vec<(String, PackageVersion)>) {
        if let Some(spec) = import_di_pacchetto(nodo) {
            if spec.namespace == "preview" {
                fuori.push((spec.name.to_string(), spec.version));
            }
        }
        for figlio in nodo.children() {
            visita(&figlio, fuori);
        }
    }
    let radice = typst::syntax::parse(sorgente);
    let mut trovati = Vec::new();
    visita(&LinkedNode::new(&radice), &mut trovati);
    trovati
}

/// Cuore testabile di [`controlla_aggiornamenti`]: cache e indice espliciti.
fn controlla_con(
    cache: &FsPackages,
    indice: &[PacchettoInfo],
    sorgente: Option<&str>,
) -> EsitoAggiornamenti {
    let documento = sorgente
        .map(|s| aggiornamenti_da(&import_preview_da_sorgente(s), indice))
        .unwrap_or_default();
    EsitoAggiornamenti {
        installati: aggiornamenti_da(&installate_in(cache), indice),
        documento,
    }
}

/// Indice di Typst Universe **già in cache**, di qualunque età e senza rete
/// (offline-first: il controllo aggiornamenti non deve mai bloccarsi sul
/// download). `Err` se non è mai stato scaricato o è illeggibile.
fn indice_da_cache() -> Result<Vec<PacchettoInfo>, String> {
    let percorso = percorso_cache_indice()?;
    let testo = std::fs::read_to_string(&percorso).map_err(|_| {
        "indice di Typst Universe non ancora scaricato: apri il pannello Pacchetti".to_string()
    })?;
    analizza_indice(&testo)
}

/// Confronta i pacchetti `@preview` installati (cache standard di Typst) e,
/// se dato, gli `#import` di `sorgente` con l'ultima versione nell'indice in
/// cache. Nessuna richiesta di rete.
pub fn controlla_aggiornamenti(sorgente: Option<&str>) -> Result<EsitoAggiornamenti, String> {
    let cache = FsPackages::system_cache()
        .ok_or_else(|| "impossibile determinare la cache dei pacchetti dell'OS".to_string())?;
    let indice = indice_da_cache()?;
    Ok(controlla_con(&cache, &indice, sorgente))
}

#[cfg(test)]
#[path = "../tests/unit/packages.rs"]
mod test;
