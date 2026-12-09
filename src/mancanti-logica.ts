/**
 * mancanti-logica.ts — «Installa i pacchetti mancanti del documento» (PEN-004, task 3).
 *
 * La compilazione non scarica più pacchetti da sola (decisione 2026-12-09): il download parte
 * solo da un gesto esplicito, cioè il comando della palette o «Inserisci» di una scheda
 * Strumenti che aggiunge un `#import "@preview/…"`. Qui stanno la chiamata al comando Tauri
 * `installa_mancanti` (che non rifiuta mai: l'errore diventa un esito) e i testi dell'esito.
 * Nessun DOM: lo verifica `mancanti.check.ts` con `invoke` simulato.
 */

import { invoke } from "@tauri-apps/api/core";

/** Ritorno di `installa_mancanti`: elementi `"@preview/nome:versione"`. */
export interface EsitoMancanti {
  installati: string[];
  gia_presenti: string[];
}

/** Esito per l'interfaccia: risposta del core, errore, oppure documento Markdown (nessuna chiamata). */
export type RisultatoMancanti = { esito: EsitoMancanti } | { errore: string } | { markdown: true };

/** Testo per un documento Markdown, come «Installa e importa» del pannello Pacchetti. */
export const TESTO_MARKDOWN =
  "Il documento è Markdown: non ha #import di Typst. Passa a un documento Typst per installare i pacchetti.";

/**
 * Installa i pacchetti `@preview` mancanti di `sorgente`, con le dipendenze.
 * `sorgente` vale `null` se il documento non è Typst: allora non chiama il core.
 */
export async function installaMancanti(sorgente: string | null): Promise<RisultatoMancanti> {
  if (sorgente === null) {
    return { markdown: true };
  }
  try {
    return { esito: await invoke<EsitoMancanti>("installa_mancanti", { sorgente }) };
  } catch (e) {
    return { errore: e instanceof Error ? e.message : String(e) };
  }
}

/** Testo per la riga di stato (comando della palette): c'è sempre un messaggio. */
export function messaggioPalette(r: RisultatoMancanti): string {
  if ("markdown" in r) {
    return TESTO_MARKDOWN;
  }
  if ("errore" in r) {
    return `Pacchetti non installati: ${r.errore}`;
  }
  const n = r.esito.installati.length;
  if (n === 0) {
    return "Nessun pacchetto mancante";
  }
  return n === 1
    ? `Installato 1 pacchetto: ${r.esito.installati[0]}`
    : `Installati ${n} pacchetti: ${r.esito.installati.join(", ")}`;
}

/**
 * Testo per il pannello di una scheda dopo «Inserisci». `null` se non c'è niente da dire
 * (tutto già presente): il paragrafo è `role="alert"` e non deve parlare a ogni inserimento.
 * Il testo inserito resta nel documento anche se l'installazione fallisce.
 */
export function messaggioScheda(r: RisultatoMancanti): string | null {
  if ("errore" in r) {
    return `⚠ Pacchetto non installato: serve internet. Il testo è nel documento. Errore: ${r.errore}`;
  }
  if ("markdown" in r || r.esito.installati.length === 0) {
    return null;
  }
  return r.esito.installati.length === 1
    ? `Pacchetto installato: ${r.esito.installati[0]}.`
    : `Pacchetti installati: ${r.esito.installati.join(", ")}.`;
}
