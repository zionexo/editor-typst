/**
 * persistenzascelta.ts — Scrittura su disco di una scelta d'aspetto (stile, motore): parte pura,
 * senza DOM né Tauri. `aspetto.ts` la usa con `salvaImpostazioni`, che serializza le scritture.
 */

/** Ultimo valore chiesto al disco per una scelta (o letto all'avvio). */
export interface UltimaRichiesta<T> {
  /** Valore di riferimento; `null` = ignoto (l'ultima scrittura chiesta è fallita). */
  valore: T | null;
  /** `true` dopo la prima scrittura chiesta: da lì il valore letto all'avvio non vale più. */
  chiesta: boolean;
}

/**
 * Chiede la scrittura di `valore` se `scrivi` è vero (deciso dal chiamante confrontando con
 * `ultima.valore`, l'ultimo valore RICHIESTO).
 *
 * D8: il riferimento si aggiorna SUBITO, non a scrittura riuscita. Con la scrittura di B in volo,
 * tornare ad A deve chiedere la scrittura di A: confrontando con l'ultimo valore scritto (ancora A)
 * la si saltava, e su disco restava B mentre l'interfaccia mostrava A.
 * Se la scrittura fallisce e il riferimento è ancora il suo valore, il riferimento diventa ignoto:
 * la scelta successiva si scrive anche se uguale (nuovo tentativo).
 * semplificazione: il confronto è sul valore, non sulla singola richiesta: B fallita con una
 * seconda B in volo azzera il riferimento → al più una scrittura in più, nessun valore perso.
 */
export function chiediScrittura<T>(
  ultima: UltimaRichiesta<T>,
  valore: T,
  scrivi: boolean,
  salva: (valore: T) => Promise<boolean>,
): void {
  if (!scrivi) {
    return;
  }
  ultima.valore = valore;
  ultima.chiesta = true;
  void salva(valore).then((ok) => {
    if (!ok && ultima.valore === valore) {
      ultima.valore = null;
    }
  });
}

/** All'avvio: il valore letto dal disco diventa il riferimento solo se nessuna scrittura è già stata chiesta. */
export function adottaLetto<T>(ultima: UltimaRichiesta<T>, letto: T): void {
  if (!ultima.chiesta) {
    ultima.valore = letto;
  }
}
