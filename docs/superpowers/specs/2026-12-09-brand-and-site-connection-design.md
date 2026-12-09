# Marchio Naturae e collegamento al sito — piano

9 dicembre 2026 · bozza da approvare · solo piano, niente è stato costruito

Riguarda le fasi 2 e 3 del design generale (`2026-12-08-naturae-transits-design.md`):
come il programma prende l'aspetto di Naturae e come parla con naturae.wiki nel modo più
semplice possibile.

## Una premessa

La validazione della fase 1 dice che il motore **non è ancora pronto per i volontari**
(`validation/REPORT.md`). Questo piano si può costruire lo stesso, in parallelo, ma il
programma non va distribuito al pubblico finché quel verdetto non cambia.

## Intento

Chi installa il programma deve riconoscere Naturae in tre secondi: stessi colori, stessi
caratteri, stesso segno, stesso tono del sito. E deve collegarlo al suo account con un
gesto solo, senza copiare chiavi né configurare niente.

## Il marchio, da dove viene

Non si inventa nulla: il marchio esiste già nel sito e nell'app mobile. Il programma lo
prende da lì.

| Elemento | Com'è oggi nel sito | Nel programma |
| --- | --- | --- |
| Segno | La **Galaxy**: semi disposti con l'angolo aureo attorno a un punto ambra. Due versioni: grande (da 48 px) e piccola (sotto i 48 px) | Icona dell'app = Galaxy grande. Icona nella barra = Galaxy piccola |
| Colori notte | fondo `#0a1626`, testo `#e9eef6`, ambra `#F2B66D` | Tema di default |
| Colori giorno | fondo `#f8f4ec`, testo `#2b2724`, accento `#8C3B2E` | Segue il tema del sistema |
| Caratteri | Newsreader (titoli), Hanken Grotesk (testo), JetBrains Mono (numeri); licenza OFL, già in `fonts/` | Gli stessi tre, inclusi nel programma |
| Movimento | Il **pulse**: un'onda che parte dal punto ambra e attraversa i semi | Il segno pulsa mentre il computer calcola, è fermo in pausa |
| Lingua e tono | Inglese, frasi semplici, nessuna enfasi | Uguale |

Il pulse è l'idea di marchio più forte: nel sito è decorazione, qui diventa il segnale
che il tuo computer sta lavorando per Naturae.

### Una sola fonte

I valori del marchio non si ricopiano a mano. Uno script prende dal repository del sito
il blocco dei colori di `style.css`, i tre caratteri e i file del segno, e li mette in
`brand/` nel repository del programma. Un test fallisce se le due copie divergono. Così
se cambi l'ambra sul sito, il programma lo segue.

### Regole di linguaggio

- Si dice sempre **candidate**, mai *planet found*. Un candidato non approvato porta la
  scritta *not verified*.
- I numeri (stelle analizzate, ore) sono in JetBrains Mono, come sul sito.
- Nessun punteggio a premi, nessuna classifica urlata: il credito è il nome sulla pagina
  del candidato.
- Il programma dice sempre cosa sta facendo e quanto sta usando del computer.

### Il nome

Proposta: **Naturae Observatory**. È il programma; *Transits* è la sua prima ricerca.
Lascia spazio ad altre ricerche in futuro senza cambiare nome. L'alternativa è
*Naturae Transits* per tutto, più diretta ma legata a un solo progetto. È una scelta tua.

## Com'è fatto il programma

Una finestra piccola e un'icona nella barra dei menu. Tre stati.

```
┌──────────────────────────────────────────┐
│  ✺ naturae.wiki            Observatory   │
│                                          │
│  Your computer is searching              │   Newsreader
│  for planets.                            │
│                                          │
│  TIC 261136679 · sector 1                │   JetBrains Mono
│  ▓▓▓▓▓▓▓▓▓▓▓░░░░░░░  61 %                │
│                                          │
│  1 284 stars analysed · 3 candidates     │
│                                          │
│  [ Pause ]            Using 6 of 12 cores│
│                                          │
│  Signed in as giuseppe · Your candidates │
└──────────────────────────────────────────┘
```

- **Non collegato**: il segno fermo, una frase su cosa fa il programma, un bottone
  *Connect to naturae.wiki*.
- **Al lavoro**: come sopra, il segno pulsa.
- **In pausa**: segno fermo, *Paused — your computer is free*. La pausa è automatica a
  batteria e quando il computer è occupato.

Menu dell'icona nella barra: stato in una riga, *Pause / Resume*, *Open*, *Quit*.

### Dove compare il marchio fuori dalla finestra

- **Nome di chi firma.** Mac e Windows mostrano il nome del firmatario quando si installa.
  Con un account Apple personale compare il tuo nome e cognome; per far comparire
  "Naturae" serve un account da organizzazione. Vale la pena deciderlo prima.
- **Pagina di download** `naturae.wiki/observatory`, nello stile del sito: cosa fa, cosa
  usa del tuo computer, cosa non fa, e i contatori dal vivo.
- **Aggiornamenti** scaricati solo da `naturae.wiki`, firmati.
- **Riga di comando**: stesso nome, `--version` mostra la versione del motore.

## Collegamento al sito, nel modo più semplice

### Accesso: un codice, nessuna chiave

Lo stesso metodo che usano le TV e `gh auth login`:

1. Il programma mostra un codice corto (per esempio `WXYZ-1234`) e apre
   `naturae.wiki/link`.
2. L'utente, già entrato nel sito, vede "Connect this computer?" con il nome del
   computer e conferma.
3. Il programma riceve un permesso che vale **solo per il calcolo** e lo salva nel
   portachiavi del sistema.

Perché questo e non altro: funziona uguale per l'app e per la riga di comando, non serve
un indirizzo speciale tipo `naturae://` né un server locale, e l'utente non copia mai
niente di segreto. Il permesso non può leggere né cancellare l'account, a differenza
della sessione dell'app mobile. Dalla pagina *Account* si vede l'elenco dei computer
collegati e si scollegano con un clic.

### Quattro chiamate

| Chiamata | Cosa fa |
| --- | --- |
| `POST /api/v1/compute/link` e `/link/poll` | Avvia il collegamento e aspetta la conferma |
| `POST /api/v1/compute/tasks/claim` | Dà un compito: stella, settori, elenco dei file, versione del motore, parametri |
| `POST /api/v1/compute/tasks/{id}/result` | Consegna il report e la sua impronta |
| `GET /api/v1/compute/me` | Stelle analizzate, candidati, per la finestra del programma |

Il programma scarica i file direttamente dall'archivio pubblico TESS; il sito non li
tocca. Se la versione del motore non è quella che il sito si aspetta, il sito risponde
"aggiornamento richiesto" e il programma si aggiorna.

### Un linguaggio comune

I tipi scambiati (compito, risultato) stanno in una libreria sola, `transit-protocol`,
usata sia dal programma sia dal sito, fissata a una versione. Così i due non possono
capirsi male.

### Cosa cambia nel sito

- Modulo nuovo `compute` accanto a `tasks`, con cinque tabelle: computer collegati,
  campagne, compiti, risultati, candidati.
- Pagina `/link` per confermare un computer.
- Pagina `/observatory` per il download.
- Nella pagina *Account*: l'elenco dei computer.
- Nel profilo pubblico: stelle analizzate e candidati.

Le pagine dei candidati, i voti e gli strumenti per l'AI restano alla fase 4.

### Verificatore

Lo stesso programma a riga di comando, avviato con una chiave da verificatore sul tuo
Mac, ricalcola i candidati. Il sito non calcola mai.

## Strade considerate

**Accesso con ritorno al programma (come l'app mobile).** Il browser rimanda al
programma con un indirizzo `naturae://`. Più fluido di un secondo, ma su desktop va
registrato in tre modi diversi sui tre sistemi, e non funziona per la riga di comando.
Scartata.

**Chiave da copiare dalla pagina Account.** La più facile da costruire, la peggiore da
usare, e abitua le persone a incollare segreti. Scartata.

**Codice da confermare sul sito. — Scelta.**

Per il marchio: **copiare i colori nel programma una volta** è più veloce ma diverge al
primo ritocco del sito; **un repository separato solo per il marchio** è la soluzione
pulita ma obbliga a toccare sito e app mobile adesso. Scelta: copia automatica con test,
che dà lo stesso risultato senza cambiare gli altri progetti.

## Ordine dei lavori

1. `brand/` con lo script e il test; libreria `transit-protocol`.
2. Nel sito: tabelle, collegamento con codice, le quattro chiamate, elenco dei computer
   in *Account*.
3. Riga di comando: `link`, `work` (prende compiti e consegna), modalità verificatore.
   Prova con una campagna sui pianeti noti.
4. App Tauri con i tre stati, il pulse, l'icona nella barra.
5. Installatori firmati, aggiornamenti, pagina `/observatory`.

I punti 1–3 non hanno bisogno di nessuna firma né account a pagamento.

## Scelte fatte da Claude, da correggere se sbagliate

- Nome *Naturae Observatory*.
- Tema notte di default.
- Accesso con codice.
- Marchio copiato dal sito con uno script, non un repository a parte.
- Il programma parla inglese, come il sito.

## Serve da te

- Il nome.
- Account Apple personale o da organizzazione (decide quale nome vede chi installa).
- Conferma che la pagina sia `naturae.wiki/observatory`.
