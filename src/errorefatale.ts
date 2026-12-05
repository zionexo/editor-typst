/**
 * errorefatale.ts — Riquadro dell'errore non gestito (rete di sicurezza di `main.ts`).
 *
 * Senza import (né CSS né Tauri), così `errorefatale.check.ts` lo carica con node.
 * Il documento arriva come parametro: nei check è un finto documento minimo.
 *
 * D3: il riquadro copre la finestra, quindi ha un pulsante «Chiudi» (anche Esc).
 * Chiudere nasconde il riquadro ma non ripara il guasto: il testo lo dice.
 * Nessun errore viene filtrato come innocuo (motivo in DECISIONI.md, 2026-12-05).
 */

/** Riversa a schermo un errore non gestito, così un guasto del frontend non resta invisibile. */
export function mostraErroreFatale(doc: Document, messaggio: string): void {
  const corpo = doc.body ?? doc.documentElement;
  const esistente = doc.getElementById("errore-fatale-testo");
  if (esistente !== null) {
    // Riquadro già aperto: si aggiorna solo il messaggio (niente pulsanti o ascoltatori doppi).
    esistente.textContent = messaggio;
    return;
  }
  const precedente = doc.activeElement as HTMLElement | null;
  const box = doc.createElement("div");
  box.id = "errore-fatale";
  box.setAttribute("role", "alertdialog");
  box.setAttribute("aria-modal", "true");
  box.setAttribute("aria-labelledby", "errore-fatale-titolo");
  box.setAttribute("aria-describedby", "errore-fatale-testo");
  // Focalizzabile da script: un clic sul testo tiene il focus nel riquadro, così Esc funziona ancora.
  box.tabIndex = -1;
  box.setAttribute(
    "style",
    "position:fixed;inset:0;z-index:99999;background:#2a0a0a;color:#f5b5b5;" +
      "font:13px/1.5 ui-monospace,monospace;padding:16px;white-space:pre-wrap;overflow:auto;",
  );
  const titolo = doc.createElement("div");
  titolo.id = "errore-fatale-titolo";
  titolo.textContent = "Errore nel frontend (vedi DevTools per i dettagli):";
  const testo = doc.createElement("div");
  testo.id = "errore-fatale-testo";
  testo.setAttribute("style", "margin:12px 0;");
  testo.textContent = messaggio;
  const nota = doc.createElement("div");
  nota.textContent =
    "«Chiudi» nasconde questo riquadro ma non ripara il guasto: " +
    "se l'editor non risponde come prima, salva il lavoro e riavvia Typster.";
  const btn = doc.createElement("button");
  btn.type = "button";
  btn.textContent = "Chiudi";
  btn.setAttribute("style", "margin-top:12px;font:inherit;padding:4px 16px;");

  function chiudi(): void {
    box.remove();
    precedente?.focus?.();
  }
  btn.addEventListener("click", chiudi);
  box.addEventListener("keydown", (ev: KeyboardEvent) => {
    if (ev.key === "Escape") {
      ev.preventDefault();
      chiudi();
    } else if (ev.key === "Tab") {
      // Il pulsante è l'unico controllo: il focus non esce verso la pagina sotto.
      ev.preventDefault();
      btn.focus();
    }
  });
  box.append(titolo, testo, nota, btn);
  corpo.appendChild(box);
  btn.focus();
}
