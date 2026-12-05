/**
 * recenti.ts — Elenco dei documenti aperti di recente (parte pura, senza DOM né Tauri).
 *
 * L'elenco vive in `Impostazioni.recenti` (percorsi assoluti, il più recente per primo).
 * Qui ci sono solo le regole: aggiunta, confronto dei percorsi e nomi da mostrare.
 */

/** Numero massimo di voci ricordate. */
export const MAX_RECENTI = 10;

/** Vero per un sorgente `.typ`/`.md` (un file); altrimenti il percorso è una cartella-progetto. */
export function eSorgente(percorso: string): boolean {
  return /\.(typ|md)$/i.test(percorso);
}

/** Forma con cui si confrontano due percorsi: Windows ignora maiuscole, barre e barra finale. */
function chiave(percorso: string): string {
  return percorso.replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
}

/** Nuovo elenco con `percorso` in testa, senza doppioni, al massimo `MAX_RECENTI` voci. */
export function aggiungiRecente(elenco: readonly string[], percorso: string): string[] {
  const k = chiave(percorso);
  return [percorso, ...elenco.filter((p) => chiave(p) !== k)].slice(0, MAX_RECENTI);
}

/**
 * Funzione che mette un percorso in testa ai recenti: rilegge l'elenco con `leggi`, lo
 * aggiorna con `aggiungiRecente` e lo scrive con `scrivi`. Un errore non arriva al chiamante.
 *
 * D12: le chiamate passano in coda, una alla volta. Con due aperture ravvicinate le due letture
 * vedevano lo stesso elenco e la seconda scrittura cancellava la voce della prima.
 */
export function creaRicordaRecente(
  leggi: () => Promise<string[]>,
  scrivi: (elenco: string[]) => Promise<void>,
): (percorso: string) => Promise<void> {
  let coda: Promise<void> = Promise.resolve();
  return (percorso) => {
    coda = coda
      .then(() => leggi())
      .then((elenco) => scrivi(aggiungiRecente(elenco, percorso)))
      .catch((): void => undefined);
    return coda;
  };
}

/** Ultimo segmento del percorso (nome del file o della cartella). */
export function nomeVoce(percorso: string): string {
  const parti = percorso.split(/[\\/]/).filter((s) => s !== "");
  return parti.length > 0 ? parti[parti.length - 1] : percorso;
}

/** Cartella che contiene la voce (percorso senza l'ultimo segmento); vuota se non c'è. */
export function cartellaVoce(percorso: string): string {
  const senzaFinale = percorso.replace(/[\\/]+$/, "");
  const i = Math.max(senzaFinale.lastIndexOf("\\"), senzaFinale.lastIndexOf("/"));
  return i > 0 ? senzaFinale.slice(0, i) : "";
}
