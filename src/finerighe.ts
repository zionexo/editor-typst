/**
 * finerighe.ts — Fine riga dei file su disco (LF / CRLF), logica pura.
 *
 * CodeMirror ricompone il documento con `\n` (`doc.toString()`), quindi un file
 * CRLF aperto e salvato verrebbe riscritto LF: diff rumorosi e, per i file
 * versionati, ogni riga "modificata". Il gestore file rileva la fine riga alla
 * lettura e la riapplica al salvataggio; l'editor e il compilatore continuano
 * a vedere solo `\n`.
 */

/** Fine riga di un file: `\n` (Unix) o `\r\n` (Windows). */
export type FineRiga = "\n" | "\r\n";

/**
 * Rileva la fine riga prevalente di `testo`. Un `\n` preceduto da `\r` conta
 * come CRLF, gli altri come LF. File misti: vince la maggioranza; a parità
 * (compreso il testo senza righe) si resta su `\n`. I `\r` isolati non contano.
 */
export function rilevaFineRiga(testo: string): FineRiga {
  let crlf = 0;
  let lf = 0;
  let i = testo.indexOf("\n");
  while (i !== -1) {
    if (i > 0 && testo.charCodeAt(i - 1) === 13) {
      crlf++;
    } else {
      lf++;
    }
    i = testo.indexOf("\n", i + 1);
  }
  return crlf > lf ? "\r\n" : "\n";
}

/** BOM UTF-8 come lo legge il backend (`read_to_string` lo tiene come U+FEFF). */
const BOM = "﻿";

/**
 * `true` se `testo` (letto da disco) inizia con il BOM UTF-8. Blocco note e
 * PowerShell 5.1 lo scrivono; l'editor non lo deve vedere (un `= Titolo` in
 * prima riga non sarebbe più a inizio riga), ma il salvataggio lo rimette.
 */
export function rilevaBom(testo: string): boolean {
  return testo.startsWith(BOM);
}

/**
 * Riscrive `testo` (nella forma dell'editor, con soli `\n`) con la fine riga
 * indicata e, se `bom`, con il BOM in testa. Normalizza prima ogni `\r\n` a
 * `\n`, così non nascono `\r\r\n` se un `\r` fosse rimasto nel testo.
 */
export function applicaFineRiga(testo: string, fine: FineRiga, bom = false): string {
  const conFine = fine === "\n" ? testo : testo.replace(/\r\n/g, "\n").replace(/\n/g, "\r\n");
  return bom ? BOM + conFine : conFine;
}

/**
 * Forma «dell'editor» di un testo: solo `\n` (CodeMirror normalizza così ogni
 * fine riga) e senza BOM in testa. Va passata a `editor.sostituisci`/`imposta`
 * DOPO aver rilevato fine riga e BOM originali con `rilevaFineRiga`/`rilevaBom`:
 * confrontare un testo CRLF con quello dell'editor farebbe risultare «diversa»
 * ogni riga.
 */
export function normalizzaFineRiga(testo: string): string {
  const senzaBom = rilevaBom(testo) ? testo.slice(BOM.length) : testo;
  return senzaBom.replace(/\r\n?/g, "\n");
}

/**
 * Testo da registrare in cronologia per il documento corrente: la forma che
 * `salva_file` scrive su disco (testo dell'editor con fine riga e BOM del file
 * riapplicati). Con soli `\n` su un file CRLF la versione non risulterebbe
 * «Identica» a quella salvata (duplicati a ogni ricarica) e la verifica di
 * integrità vedrebbe un troncamento.
 */
export function contenutoPerCronologia(testoEditor: string, fine: FineRiga, bom = false): string {
  return applicaFineRiga(testoEditor, fine, bom);
}
