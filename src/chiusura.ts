/**
 * chiusura.ts — Stato del controllo alla chiusura della finestra (F5-013, D11).
 *
 * Logica pura, senza DOM né Tauri: la usa `main.ts` nel gestore `onCloseRequested`.
 * Due fatti:
 * - una sola richiesta di chiusura alla volta (un secondo clic mentre la domanda è
 *   aperta si ignora);
 * - la via di fuga: se la domanda «salvare?» fallisce con modifiche non salvate, la
 *   prima volta si resta aperti; se fallisce anche alla richiesta successiva si chiude
 *   comunque (un guasto non deve intrappolare l'utente). La via di fuga vale solo per
 *   la richiesta subito dopo il guasto: una domanda riuscita o la chiusura la spengono.
 */

export interface ControlloChiusura {
  /** Nuova richiesta di chiusura: `false` se un'altra è in corso (va ignorata). */
  inizia(): boolean;
  /** La domanda ha risposto (qualunque risposta): la via di fuga si spegne. */
  riuscita(): void;
  /**
   * La domanda è fallita. Restituisce `true` se si chiude comunque: senza modifiche
   * non salvate, o al secondo guasto di fila. Altrimenti `false`: si resta aperti
   * e la via di fuga si arma per la richiesta successiva.
   */
  guasto(modificato: boolean): boolean;
  /** Fine della richiesta (da chiamare in `finally`). */
  fine(): void;
}

export function creaControlloChiusura(): ControlloChiusura {
  /** `true` mentre una richiesta è in corso. */
  let inCorso = false;
  /** `true` dopo un guasto della domanda con modifiche non salvate. */
  let viaDiFuga = false;
  return {
    inizia(): boolean {
      if (inCorso) {
        return false;
      }
      inCorso = true;
      return true;
    },
    riuscita(): void {
      viaDiFuga = false;
    },
    guasto(modificato: boolean): boolean {
      if (!modificato || viaDiFuga) {
        viaDiFuga = false;
        return true;
      }
      viaDiFuga = true;
      return false;
    },
    fine(): void {
      inCorso = false;
    },
  };
}
