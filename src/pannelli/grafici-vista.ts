/**
 * grafici-vista.ts — Vista «Grafici» del pannello Strumenti (v1): si incolla una
 * tabella (prima colonna X, le altre serie), si sceglie linee, punti o barre e si
 * inserisce il grafico (`lilaq` o `cetz`) alla posizione del cursore. L'import del pacchetto
 * si aggiunge in cima al documento solo se manca. Logica in `grafici-logica.ts`.
 */

import { campoForm, creaErroreScheda, el, pulsante } from "./dom";
import { PACCHETTI, pianoInserimento, type PianoInserimento } from "./equazioni-logica";
import {
  MOTORI_GRAFICO,
  TIPI_GRAFICO,
  analizzaTabella,
  generaGrafico,
  type MotoreGrafico,
  type OpzioniGrafico,
  type TipoGrafico,
} from "./grafici-logica";

/** Dipendenze della vista (le fornisce il pannello Strumenti). */
export interface OpzioniVistaGrafici {
  testoEditor: () => string;
  selezione: () => { da: number; a: number };
  sostituisci: (cambi: PianoInserimento["cambi"], selezione: { da: number; a: number }) => void;
  onAvviso: (messaggio: string) => void;
  /** Il pulsante «‹ Strumenti» già costruito. */
  indietro: () => HTMLElement;
  /** Chiede il ridisegno della vista. */
  ridisegna: () => void;
}

export interface VistaGrafici {
  elementi(): HTMLElement[];
}

/** Crea la vista Grafici. */
export function creaVistaGrafici(opz: OpzioniVistaGrafici): VistaGrafici {
  let tabella = "";
  const o: OpzioniGrafico = {
    motore: "lilaq",
    tipo: "linee",
    titolo: "",
    etichettaX: "",
    etichettaY: "",
    legenda: true,
    didascalia: "",
    etichetta: "",
  };

  function testo(valore: string, id: string, etichetta: string, scrivi: (v: string) => void, segnaposto = ""): HTMLElement {
    const i = el("input", "str-input");
    i.type = "text";
    i.value = valore;
    i.placeholder = segnaposto;
    i.addEventListener("input", () => scrivi(i.value));
    return campoForm(etichetta, i, id);
  }

  // Errore di validazione accanto al pulsante (E8, come nel Gantt); si nasconde a ogni ridisegno.
  const errore = creaErroreScheda();
  const segnala = (messaggio: string): void => {
    errore.mostra(`⚠ Grafico non inserito. ${messaggio}`);
    opz.onAvviso(messaggio);
  };

  function inserisci(): void {
    const analisi = analizzaTabella(tabella);
    if ("errore" in analisi) {
      segnala(analisi.errore);
      return;
    }
    const codice = generaGrafico(analisi.dati, o);
    if (codice === null) {
      segnala("L'etichetta deve iniziare con una lettera (es. fig:andamento)");
      return;
    }
    errore.nascondi();
    const piano = pianoInserimento(opz.testoEditor(), opz.selezione(), codice, MOTORI_GRAFICO.find((m) => m.id === o.motore)?.pacchetti ?? ["lilaq"]);
    opz.sostituisci(piano.cambi, piano.selezione);
    opz.onAvviso("Grafico inserito");
  }

  function elementi(): HTMLElement[] {
    errore.nascondi();
    const fuori: HTMLElement[] = [opz.indietro(), el("h3", "str-titolo", "Grafici")];

    // Dati
    const t = el("textarea", "str-input str-formula");
    t.rows = 6;
    t.value = tabella;
    t.placeholder = "tempo;temperatura\n0;20\n1;22\n2;21";
    t.setAttribute("spellcheck", "false");
    const stato = el("p", "str-descrizione");
    // Avviso non bloccante sui dati (E18, «1.234»): senza role="alert", che parlerebbe a ogni tasto.
    const avviso = el("p", "str-descrizione str-avviso");
    const aggiornaStato = (): void => {
      avviso.textContent = "";
      avviso.hidden = true;
      if (tabella.trim() === "") {
        stato.textContent = "La prima colonna è X, le altre sono le serie. Separatori: tab, ; o spazi.";
        return;
      }
      const r = analizzaTabella(tabella);
      stato.textContent =
        "errore" in r
          ? r.errore
          : `${r.dati.x.length} righe, ${r.dati.serie.length} serie`;
      if ("avvisi" in r && r.avvisi.length > 0) {
        avviso.textContent = `⚠ ${r.avvisi.join(" ")}`;
        avviso.hidden = false;
      }
    };
    t.addEventListener("input", () => {
      tabella = t.value;
      aggiornaStato();
    });
    aggiornaStato();
    fuori.push(campoForm("Dati (incolla una tabella)", t, "str-gr-tabella"), stato, avviso);

    // Libreria: lilaq per i grafici di dati standard, CeTZ per quelli da ritoccare a mano
    const motore = el("select", "str-input");
    for (const m of MOTORI_GRAFICO) {
      const op = el("option", undefined, m.etichetta);
      op.value = m.id;
      op.selected = m.id === o.motore;
      motore.append(op);
    }
    const nota = el("p", "str-descrizione");
    const aggiornaNota = (): void => {
      const m = MOTORI_GRAFICO.find((x) => x.id === o.motore);
      const versioni = (m?.pacchetti ?? []).map((p) => `${p} ${PACCHETTI[p].versione}`).join(" + ");
      nota.textContent = `${m?.descrizione ?? ""} Pacchetti: ${versioni} (si installano quando inserisci il grafico; serve la rete).`;
    };
    motore.addEventListener("change", () => {
      o.motore = motore.value as MotoreGrafico;
      aggiornaNota();
    });
    aggiornaNota();
    fuori.push(campoForm("Libreria", motore, "str-gr-motore"), nota);

    // Tipo
    const tipo = el("select", "str-input");
    for (const g of TIPI_GRAFICO) {
      const op = el("option", undefined, g.etichetta);
      op.value = g.id;
      op.selected = g.id === o.tipo;
      tipo.append(op);
    }
    tipo.addEventListener("change", () => {
      o.tipo = tipo.value as TipoGrafico;
    });
    fuori.push(campoForm("Tipo di grafico", tipo, "str-gr-tipo"));

    // Testi
    fuori.push(
      testo(o.titolo, "str-gr-titolo", "Titolo", (v) => (o.titolo = v)),
      testo(o.etichettaX, "str-gr-x", "Etichetta asse X", (v) => (o.etichettaX = v), "Tempo (s)"),
      testo(o.etichettaY, "str-gr-y", "Etichetta asse Y", (v) => (o.etichettaY = v), "Temperatura (°C)"),
    );
    const c = el("input");
    c.type = "checkbox";
    c.checked = o.legenda;
    c.addEventListener("change", () => {
      o.legenda = c.checked;
    });
    const riga = el("label", "str-casella");
    riga.append(c, el("span", undefined, "Legenda con i nomi delle serie"));
    fuori.push(
      riga,
      testo(o.didascalia, "str-gr-didascalia", "Didascalia (crea una figura)", (v) => (o.didascalia = v)),
      testo(o.etichetta, "str-gr-etichetta", "Etichetta (per citarla)", (v) => (o.etichetta = v), "fig:andamento"),
      errore.el,
      pulsante("Inserisci nel documento", "str-primario", inserisci),
      el("p", "str-descrizione", "Il grafico va alla posizione del cursore."),
    );
    return fuori;
  }

  return { elementi };
}
