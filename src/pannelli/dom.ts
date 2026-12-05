/**
 * dom.ts — Costruttori DOM minimi condivisi dalle viste del pannello «Strumenti».
 * Solo `createElement` e `textContent` (mai `innerHTML`), come il resto del frontend.
 */

/** Crea un elemento con classe e testo. */
export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  classe?: string,
  testo?: string,
): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (classe !== undefined) {
    e.className = classe;
  }
  if (testo !== undefined) {
    e.textContent = testo;
  }
  return e;
}

/** Pulsante di tipo `button` con classe e azione. */
export function pulsante(testo: string, classe: string, click: () => void): HTMLButtonElement {
  const b = el("button", classe, testo);
  b.type = "button";
  b.addEventListener("click", click);
  return b;
}

/** Paragrafo d'errore di validazione di una scheda (E8). */
export interface ErroreScheda {
  /** Il paragrafo: va messo subito prima del pulsante che convalida. */
  el: HTMLParagraphElement;
  /** Mostra il testo così com'è (il chiamante compone il prefisso «⚠ … non inserito.»). */
  mostra(testo: string): void;
  /** Nasconde il paragrafo e ne toglie il testo. */
  nascondi(): void;
}

/**
 * Errore ben visibile accanto al pulsante (la riga di stato, `aria-live=polite`, si perde
 * di vista). `role="alert"` lo fa annunciare quando compare. Nasce nascosto e vuoto.
 */
export function creaErroreScheda(): ErroreScheda {
  const p = el("p", "str-descrizione str-avviso");
  p.setAttribute("role", "alert");
  p.hidden = true;
  return {
    el: p,
    mostra(testo: string): void {
      p.textContent = testo;
      p.hidden = false;
    },
    nascondi(): void {
      p.hidden = true;
      p.textContent = "";
    },
  };
}

/** Etichetta + controllo, collegati da `for`/`id`. */
export function campoForm(etichetta: string, controllo: HTMLElement, id: string): HTMLElement {
  controllo.id = id;
  const l = el("label", "str-campo");
  l.htmlFor = id;
  l.append(el("span", "str-etichetta", etichetta), controllo);
  return l;
}
