/**
 * annullamento.ts — Sostituzioni del documento che azzerano la cronologia di annullamento (D1).
 *
 * Aprire un file, crearne uno nuovo, convertirlo o ricaricarlo da disco sostituisce il
 * documento: non è una modifica dell'utente. Se la sostituzione restasse nella cronologia di
 * `history()`, Ctrl+Z rimetterebbe il testo del documento precedente dentro quello nuovo, e il
 * salvataggio lo scriverebbe sul file sbagliato.
 *
 * Modulo senza DOM: dipende solo da `@codemirror/state`, così la verifica gira in node.
 */
import type { ChangeSpec, Compartment, EditorState, Extension, TransactionSpec } from "@codemirror/state";

/** Il minimo di `EditorView` che serve qui: lo stato corrente e `dispatch`. */
export interface VistaMinima {
  readonly state: EditorState;
  dispatch(spec: TransactionSpec): void;
}

/**
 * Applica `cambio` e poi azzera la cronologia di annullamento (e di ripristino).
 *
 * @param base          compartment che contiene `history()` (in Typster: `basicSetup`).
 * @param contenutoBase estensioni da rimettere nel compartment (le stesse di prima).
 */
export function sostituisciAzzerandoAnnullamento(
  vista: VistaMinima,
  cambio: ChangeSpec,
  base: Compartment,
  contenutoBase: Extension,
): void {
  // La sostituzione è la sola transazione che cambia il testo: segnala la modifica al chiamante.
  vista.dispatch({ changes: cambio });
  // CodeMirror non ha un comando per svuotare la cronologia. Un campo di stato tolto dalla
  // configurazione e poi rimesso riparte dal valore iniziale: con `history()` dentro `base`,
  // svuotare e riempire il compartment azzera annullamento e ripristino.
  // `Transaction.addToHistory.of(false)` da solo non basta: gli eventi precedenti restano e
  // vengono rimappati (l'annullamento di una cancellazione reinserirebbe il testo vecchio).
  vista.dispatch({ effects: base.reconfigure([]) });
  vista.dispatch({ effects: base.reconfigure(contenutoBase) });
}
