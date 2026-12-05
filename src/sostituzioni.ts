/**
 * sostituzioni.ts — Avvolge le sostituzioni in blocco del documento (`imposta`/`sostituisci`)
 * con le reazioni di `main.ts` (D1, E6).
 *
 * Prima di ogni sostituzione si chiama `prima` (a testo ancora vecchio), dopo si chiama
 * `dopo` (a testo già nuovo), anche con testo identico. Il wrapper inoltra TUTTI gli
 * argomenti: in particolare `azzeraAnnullamento` di `sostituisci` (D1, ricarica da disco).
 *
 * Modulo senza DOM: la verifica (`sostituzioni.check.ts`) gira in node.
 */

/** Il minimo di `Editor` che serve qui. */
export interface EditorSostituibile {
  imposta(testo: string): void;
  sostituisci(testo: string, azzeraAnnullamento?: boolean): void;
}

/** Sostituisce `imposta` e `sostituisci` di `editor` con versioni che chiamano `prima` e `dopo`. */
export function avvolgiSostituzioni(
  editor: EditorSostituibile,
  prima: (testo: string) => void,
  dopo: () => void,
): void {
  const impostaOrig = editor.imposta;
  const sostituisciOrig = editor.sostituisci;
  editor.imposta = (testo: string) => {
    prima(testo);
    impostaOrig(testo);
    dopo();
  };
  // D1-bis: il secondo argomento va inoltrato. TypeScript accetta anche un wrapper con
  // meno parametri, e la cronologia non si azzerava più dopo «Ricarica dal disco».
  editor.sostituisci = (testo: string, azzeraAnnullamento?: boolean) => {
    prima(testo);
    sostituisciOrig(testo, azzeraAnnullamento);
    dopo();
  };
}
