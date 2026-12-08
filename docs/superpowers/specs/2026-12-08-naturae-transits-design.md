# Naturae Transits — design

8 dicembre 2026 · bozza da approvare

## Intento

Dare a chi visita naturae.wiki un modo per partecipare a una ricerca vera: installa un
programma col marchio Naturae, il suo computer cerca transiti di esopianeti nelle curve di
luce pubbliche di TESS, e se ne esce un candidato solido il suo nome è sulla pagina della
scoperta.

Il calcolo non è il collo di bottiglia (un settore intero gira in un giorno su un Mac). Il
programma serve quindi a far partecipare le persone e a rendere il lavoro verificabile e
firmabile, non a comprare potenza di calcolo. Il progetto deve funzionare bene anche con
un solo volontario: Giuseppe.

## Obiettivi

1. Una ricerca di transiti corretta e riproducibile: stessa curva, stessa versione, stesso
   risultato su qualsiasi macchina.
2. Un programma che un non tecnico installa in due minuti su Mac, Windows o Linux e che
   non disturba il computer.
3. Ogni risultato legato a un account Naturae, così i crediti sono automatici.
4. Nessun candidato pubblicato senza ricontrollo del server e approvazione di Giuseppe.

## Non obiettivi (per ora)

- Compatibilità con BOINC e partecipazione ad altri progetti (Einstein@home, Rosetta).
- Calcolo su Android e iPhone.
- Immagini a campo intero (FFI): solo curve di luce a 2 minuti già estratte da SPOC.
- GPU.
- L'AI dentro il programma. L'AI dell'utente lavora dal connettore MCP del sito, che
  esiste già.

## Cosa sarebbe un fallimento anche se "funziona"

- Un falso pianeta pubblicato col nome Naturae.
- Un programma che scalda o rallenta il PC di chi lo ha installato per fiducia.
- Un programma che può eseguire codice arrivato dal server.
- Risultati che non si possono ricalcolare da zero un anno dopo.

## Strade considerate

**A. BOINC sotto, marchio Naturae sopra.** Dà gratis distribuzione dei compiti, verifica e
client per tre sistemi. Ma il client è C++, il server è uno stack PHP/MySQL a parte da
mantenere, e rinominare il client vuol dire tenere un fork. Troppo peso per un carico che
un Mac regge da solo. Scartata; resta possibile in futuro perché il motore di ricerca sarà
una libreria separata.

**B. Niente programma: il calcolo gira su un server, la community controlla i candidati
sul sito.** È la più economica e attacca il vero collo di bottiglia. Ma toglie la cosa che
distingue Naturae: "il mio computer ha trovato questo". Non scartata del tutto: la parte
di controllo sul sito entra comunque nel progetto (fase 4).

**C. Client proprio in Rust, coordinatore dentro il sito. — Scelta.** Il sito è già un
server Rust (axum, Postgres) con account, profili pubblici, token per le app e un sistema
di compiti. Un client Rust è un solo file firmato, senza Python da installare, e condivide
con il server lo stesso codice di ricerca: il server può ricalcolare qualsiasi risultato
con la stessa identica libreria. Il costo è scrivere e validare la ricerca dei transiti in
Rust invece di usare le librerie Python già pronte.

Questa scelta cambia una decisione del riassunto ("pipeline tutta in Python"): Python
resta come riferimento per i test, non come pipeline.

## Come è fatto

Un repository nuovo e pubblico, `Naturae-wiki/transits`, con un workspace Cargo:

| Parte | Cosa fa |
| --- | --- |
| `transit-core` (libreria) | Legge la curva di luce, la pulisce, cerca i transiti, calcola i controlli. Nessuna rete, nessun file: dati in ingresso, risultato in uscita. |
| `transit-protocol` (libreria) | I tipi scambiati tra client e server (compito, risultato), versionati. |
| `naturae-transits` (riga di comando) | Analizza una stella o una lista, in locale o prendendo compiti dal server. È anche il motore dell'app. |
| `naturae-desktop` (app) | Finestra piccola e icona nella barra: accedi, avvia/pausa, quanta CPU, stelle analizzate, i tuoi candidati. |

Nel sito (`Naturae-wiki/website`) un modulo nuovo, `compute`, accanto a `tasks`.

### Il motore di ricerca (`transit-core`)

- **Ingresso**: i file FITS a 2 minuti di SPOC per una stella, tutti i settori disponibili.
  Si usa il flusso PDCSAP e si scartano i punti con flag di qualità.
- **Pulizia**: si toglie l'andamento lento della stella con un filtro robusto a finestra
  scorrevole, più larga del transito più lungo cercato.
- **Ricerca periodica**: Box Least Squares su una griglia di periodi fissa e documentata.
- **Ricerca di cali singoli**: una finestra scorrevole che cerca un solo calo
  significativo. Serve per i pianeti con un transito solo, la nicchia più probabile.
- **Controlli automatici** su ogni segnale: rapporto segnale/rumore, profondità dei
  transiti pari contro dispari, eclisse secondaria a mezza fase, forma a V o a U, numero
  di transiti, coincidenza con buchi nei dati o con i momenti di scarico dei giroscopi.
- **Uscita**: un elenco di segnali con i loro numeri, più la versione dell'algoritmo e
  l'impronta (SHA-256) dei file letti.
- **Riproducibilità**: numeri a 64 bit, nessuna ottimizzazione che cambi l'aritmetica,
  ordine delle somme fisso anche con più core. L'obiettivo è lo stesso risultato bit per
  bit; se tra piattaforme non si ottiene, il confronto usa una tolleranza dichiarata.

TLS (più sensibile di BLS) è un miglioramento successivo: prima un algoritmo semplice e
dimostrato corretto.

### Come si dimostra che è corretto

1. **Confronto con Python**: su un insieme fisso di stelle, i risultati devono coincidere
   con quelli di lightkurve/astropy BLS entro una tolleranza. I valori di riferimento sono
   salvati nel repository; Python serve solo a rigenerarli.
2. **Pianeti noti**: il motore deve ritrovare una lista di pianeti TESS confermati, con
   periodo e profondità giusti.
3. **Iniezione e recupero**: si aggiungono transiti finti a curve vere e si misura quanti
   ne ritrova, per raggio e periodo. Questa curva di sensibilità va pubblicata: è quello
   che un referee chiede.
4. **Binarie a eclisse note**: devono essere segnalate come tali dai controlli.

Senza questi quattro passi non si distribuisce niente ai volontari. Le soglie numeriche
(quanti pianeti noti ritrovati, quante binarie riconosciute) si fissano nel piano della
fase 1, prima di guardare i risultati. Il parere del docente non blocca le fasi 2-4;
blocca la fase 5, cioè qualsiasi cosa esca col nome Naturae.

### Compiti e campagne

- Una **campagna** è una lista di stelle, i parametri di ricerca e una versione
  dell'algoritmo. La prima è una campagna di prova su stelle con pianeti già noti.
- Un **compito** è una stella. Il server dà l'identificativo TIC e l'elenco dei file; il
  client li scarica direttamente dall'archivio pubblico MAST, così il sito non paga banda.
- Il client non riceve mai codice dal server, solo parametri entro limiti fissati nel
  programma.

### Verifica dei risultati

- Quante copie servono lo decide la campagna. Con pochi volontari: una copia sola. Con
  tanti: due account diversi, che devono coincidere, impronte dei file comprese; se non
  coincidono, il compito va a un terzo.
- Ogni segnale sopra soglia viene **ricalcolato da un verificatore fidato** prima di
  diventare un candidato, e così anche un campione casuale dei compiti senza segnali. I
  candidati sono rari, quindi costa poco.
- Il verificatore fidato è lo stesso programma a riga di comando, avviato con una chiave
  da verificatore, sul Mac di Giuseppe o su un server a parte. Il sito non fa mai calcoli
  dentro di sé: è una macchina sola e deve restare libera per servire le pagine.
- Il server incrocia i candidati con la lista dei TOI, i pianeti confermati e i cataloghi
  di binarie a eclisse, e scarta i noti.
- Un risultato con versione vecchia dell'algoritmo viene rifiutato: il client si aggiorna.

### Il coordinatore nel sito

- Tabelle Postgres nuove: campagne, compiti, assegnazioni, risultati, candidati.
- API sotto `/api/v1/compute`: prendi un compito, consegna un risultato, le mie
  statistiche.
- Account: quelli dei lettori (Postgres; Apple, Google o GitHub), non i volontari del
  wiki, che sono solo GitHub e non hanno database.
- Accesso: **pezzo nuovo**. Il programma apre il browser, l'utente accede al sito e
  autorizza quel computer; il programma riceve un token che vale solo per `compute` e si
  revoca dalle impostazioni dell'account. Il token dell'app mobile non va riusato: è una
  sessione piena, può anche cancellare l'account.
- Un compito assegnato e non consegnato scade e torna disponibile.
- Limiti per account, come per i compiti del wiki.

### L'app

- Tauri: finestra leggera con l'interfaccia in HTML, così riusa colori e caratteri del
  sito. Il motore gira come processo separato a bassa priorità.
- Di default usa metà dei core, si ferma a batteria e quando il computer è in uso
  intenso. Tutto regolabile; in pausa non consuma niente.
- Parte solo quando l'utente la avvia. L'avvio automatico è una scelta esplicita.
- Aggiornamenti firmati. Installatori: Mac firmato e notarizzato, Windows firmato, Linux
  AppImage.
- Non raccoglie niente oltre a risultati, versione e sistema operativo.

### Candidati sul sito e AI

- Ogni candidato ha una pagina: curva piegata sul periodo, pari contro dispari, i numeri
  dei controlli, chi l'ha calcolato.
- Gli utenti registrati votano: pianeta, binaria, rumore. È il controllo a occhio.
- Prima dell'approvazione la pagina è visibile solo a chi ha fatto l'accesso, porta la
  scritta "non verificato" e non è indicizzata dai motori di ricerca. Chi ha calcolato il
  segnale lo vede tra "i tuoi candidati" con la stessa scritta.
- Il connettore MCP che il sito ha già riceve due strumenti nuovi: prendi un candidato da
  controllare, consegna il giudizio con le motivazioni. L'AI è dell'utente ed è l'utente a
  lanciarla. Oggi il connettore riconosce solo l'accesso GitHub dei volontari del wiki:
  collegarlo agli account dei lettori è lavoro di questa fase, non un'aggiunta da poco.
- Giuseppe approva prima che un candidato diventi una pagina pubblica di Naturae e prima
  di ogni segnalazione a ExoFOP.

### Crediti e dati

- Profilo pubblico: stelle analizzate, candidati calcolati, candidati controllati.
- Risultati pubblicati con licenza CC BY 4.0; per ogni campagna chiusa un archivio su
  Zenodo con DOI.
- Codice con licenza MIT, come il plugin Naturae.
- Chi presta il PC va nei ringraziamenti; chi trova e verifica un candidato è coautore.
  "Chi trova" è l'account del primo risultato valido; "chi verifica" sono gli account
  il cui giudizio motivato Giuseppe ha usato.
- Nome vero, consenso e affiliazione si chiedono solo quando un candidato arriva alla
  pubblicazione, a mano. Il programma non li raccoglie.

## Ordine dei lavori

1. **Motore e riga di comando.** `transit-core` più i quattro test di correttezza. Si usa
   sul Mac di Giuseppe. Già da solo è un risultato: un codice aperto e validato.
2. **Coordinatore.** Modulo `compute` nel sito; la riga di comando prende compiti e
   consegna. Campagna di prova sui pianeti noti con pochi amici.
3. **App desktop.** Tauri, installatori firmati, aggiornamenti, pagina di download.
4. **Candidati sul sito.** Pagine, voti, strumenti MCP, approvazione.
5. **Prima campagna vera** sulla nicchia scelta, e prima segnalazione.

Ogni fase ha il suo piano e si può fermare lì senza buttare niente.

## Scelte fatte da Claude, da correggere se sbagliate

- Strada C e workspace con quattro parti.
- BLS e ricerca di cali singoli prima, TLS dopo.
- Un compito = una stella con tutti i suoi settori.
- Copie per compito decise dalla campagna, più ricalcolo di un verificatore fidato.
- Account dei lettori e token nuovo solo per il calcolo.
- Candidati visibili agli utenti registrati, con la scritta "non verificato", prima
  dell'approvazione.
- Parere del docente obbligatorio solo prima di pubblicare.
- Tauri per l'app.
- MIT per il codice, CC BY 4.0 per i risultati.
- Nome di lavoro "Naturae Transits".

## Lasciato a chi costruisce

- Libreria per leggere i FITS (meglio se tutta in Rust, per compilare facile sui tre
  sistemi).
- Larghezza del filtro, griglia dei periodi, soglie: da fissare con i test di iniezione.
- Schema esatto delle tabelle e delle API.
- Come scoprire l'elenco dei file su MAST (API di MAST o copia pubblica su AWS).

## Serve da Giuseppe

- Account Apple Developer per firmare su Mac (forse c'è già per l'app iOS) e un
  certificato per Windows, prima della fase 3.
- La nicchia della prima campagna vera, prima della fase 5.
- Un docente di astrofisica che guardi la validazione della fase 1.
