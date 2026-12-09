/**
 * barrastato.ts — Logica pura dello stato accanto al nome del file (`#stato`). Nessun DOM:
 * testata in `barrastato.check.ts`.
 *
 * D4: un avviso del gestore file («ricaricato…», «File rinominato dall'esterno»…) resta
 * leggibile per `AVVISO_MIN_MS`: la compilazione che di solito parte subito dopo non lo
 * sovrascrive, ma aspetta. Gli annunci vocali della compilazione sono solo i cambi di esito.
 */

/** Durata minima di visibilità di un avviso, in ms. */
export const AVVISO_MIN_MS = 6000;

/** Testi transitori della compilazione: si mostrano, non si annunciano. */
export const TESTO_COMPILAZIONE = "Compilazione…";
export const TESTO_IN_ATTESA = "In attesa…";
/** PEN-003: avviso di compilazione lenta. Non è transitorio: si annuncia a voce. */
export const TESTO_COMPILAZIONE_LENTA =
  "La compilazione richiede molto tempo. Typst non si può fermare: controlla i cicli lunghi nel documento.";

/** Avviso mostrato e istante in cui è stato mostrato. */
export interface Avviso {
  testo: string;
  dal: number;
}

/**
 * ms da attendere prima di scrivere lo stato della compilazione al posto di `avviso`;
 * `null` = si scrive subito. Si scrive subito se non c'è avviso, se è già scaduto o se nel
 * frattempo un altro messaggio lo ha sostituito (`mostrato` è il testo ora visibile).
 */
export function attesaAvviso(
  avviso: Avviso | null,
  mostrato: string,
  ora: number,
  minimo: number = AVVISO_MIN_MS,
): number | null {
  if (avviso === null || mostrato !== avviso.testo) return null;
  const resto = minimo - (ora - avviso.dal);
  return resto > 0 ? resto : null;
}

/**
 * `true` se lo stato della compilazione `testo` merita un annuncio vocale: mai i transitori
 * («Compilazione…», «In attesa…»), e solo se diverso dall'ultimo annunciato (`null` =
 * nessuno). Così una battuta che non cambia l'esito non produce annunci.
 */
export function annunciareStatoCompilazione(testo: string, ultimo: string | null): boolean {
  if (testo === TESTO_COMPILAZIONE || testo === TESTO_IN_ATTESA) return false;
  return testo !== ultimo;
}
