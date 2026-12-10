# Secondo progetto di calcolo — proposta

10 dicembre 2026 · proposta da approvare · nessun codice scritto

## In breve

- **Proposta: animali reticolari e percolazione sul reticolo cubico.** Contare, uno per uno, tutti i "policubi" (insiemi connessi di cubetti su una griglia 3D), suddivisi per numero di cubetti `n` e per perimetro `t`. Da queste tabelle si ricavano i coefficienti della serie di bassa densità della percolazione di sito sul reticolo cubico semplice: un oggetto di fisica statistica. Aritmetica solo intera, nessun file da scaricare, memoria sotto 1 MB e un totale noto da riprodurre esattamente prima di estendere qualsiasi cosa.
- **Record da estendere.** I polinomi di perimetro sul reticolo cubico arrivano a `n = 18`, e la serie della dimensione media dei grappoli fino all'ordine 18. Sono di Luther e Mertens, 2011 ([arXiv:1106.1078](https://arxiv.org/abs/1106.1078), Tabelle 1 e 5). Il solo numero di policubi arriva a `n = 22` (OEIS [A001931](https://oeis.org/A001931), Thompson, febbraio 2024).
- **Prima campagna.** Polinomi di perimetro per `n = 19, 20`, stimati in 2.500–10.000 ore-core. Danno tre coefficienti nuovi della serie (ordini 19, 20, 21) e un controllo esatto contro due numeri già pubblicati da altri (A001931 a(20) e a(21)).
- **Seconda scelta: soglie di percolazione con Monte Carlo a interi.** Riguardano reticoli che la [tabella pubblica](https://en.wikipedia.org/wiki/Percolation_threshold) conosce solo a 3–4 cifre. Il determinismo è naturale anche qui, ma il risultato è statistico e non si controlla con un'identità esatta.
- **Con onestà.** Quasi tutte le candidate sono giocattoli o campi già saturi. Anche la proposta ha un valore scientifico modesto: completa una tabella ferma dal 2011, non cambia la fisica. Il vantaggio vero è che ogni risultato si può dimostrare giusto o sbagliato.

## Fonti: cosa ho verificato oggi e cosa ricordo

Verificato oggi (10 dicembre 2026) leggendo la pagina:

- OEIS [A001931](https://oeis.org/A001931): policubi fissi noti fino a a(22) = 306405169166373418. a(19) viene da Luther e Mertens (2011), a(20) da Dodds (2023), a(21) e a(22) da Thompson (2024) con l'algoritmo di Dodds. [A000162](https://oeis.org/A000162) (policubi a meno di rotazioni) arriva anch'esso a 22.
- Il [programma di Dodds](https://oeis.org/A001931/a001931_1.cs.txt), commentato da Günter Rote nel settembre 2025: è l'algoritmo di Redelmeier con gli ultimi tre livelli contati per combinatoria. Non tiene conto del perimetro.
- Il [port in Rust di Thompson](https://github.com/philthompson/polycubes-dodds): `n = 22` è stato calcolato su una macchina AWS a 64 thread "over a period of 10 days", quindi al massimo circa 15.000 ore-thread. `n = 18` richiede 40 minuti su un Mac mini M1 con 8 thread.
- Luther e Mertens, [arXiv:1106.1078](https://arxiv.org/abs/1106.1078), letti nel PDF. Tabella 1: in d = 3 i polinomi di perimetro arrivano a n = 18 e A3(n) a 19. Tabella 5: coefficienti b3(r) della dimensione media dei grappoli fino a r = 18, con b3(18) = 17795165832. Formula (7): A(n+1) si ricava dai polinomi di perimetro fino a n. Velocità: 2·10^7 animali al secondo su un Core 2 Duo, cioè circa 100 cicli per animale.
- La pagina dati di Mertens (`www-e.ovgu.de/mertens/animals`), che dovrebbe contenere i polinomi di perimetro per esteso, **non si è potuta raggiungere** (errore DNS). Neanche l'indirizzo vecchio `www.ovgu.de/mertens/research/animals` è servito: risponde 404.
- Una ricerca web non ha trovato un'estensione dei polinomi di perimetro in 3D dopo il 2011, né un a(23) dei policubi. La ricerca non è esaustiva.
- Record vicini: poliomini fissi fino a n = 70 (Barequet e Ben-Shachar, ALENEX 2024, [A001168](https://oeis.org/A001168)); camminate autoevitanti sul quadrato fino a 79 passi (Jensen 2013, [A001411](https://oeis.org/A001411)); benzenoidi, con il b-file che arriva a h = 35 ([A018190](https://oeis.org/A018190)); fullereni generati fino a 400 vertici e contati con formula esatta ([arXiv:2304.01655](https://arxiv.org/abs/2304.01655)).
- Progetti esistenti: [elenco BOINC](https://boinc.berkeley.edu/projects.php). Nessun progetto vi tratta animali reticolari, percolazione o chimica quantistica. SIDock@home fa docking. QuChemPedIA@home risulta "Completed" su [BOINCsynergy](https://boincsynergy.ca/wiki/QuChemPedIA@home). Il gruppo di Liao ha trovato 10.059 orbite periodiche 3D dei tre corpi su un supercalcolatore nazionale ([arXiv:2508.08568](https://arxiv.org/abs/2508.08568)). Una comunità amatoriale conta già policubi in modo distribuito ([pbj4/polycubes](https://github.com/pbj4/polycubes)).
- Soglie di percolazione ([Wikipedia](https://en.wikipedia.org/wiki/Percolation_threshold)): cubico semplice di sito 0.3116077(2) e di legame 0.24881182(10) (Wang et al. 2013). Ci sono molti reticoli a 3–4 cifre, per esempio ipercubico 4D con terzi vicini, sito 0.04540(23), e bcc 5D, sito 0.0446(4).

Ricordato e non ricontrollato oggi (da verificare prima di citarlo): PubChemQC (Nakata, circa 10^8 calcoli DFT), QM9, OMol25 di Meta (2025, oltre 10^8 calcoli DFT), WIGXJPF per i simboli 3j/6j/9j, le serie di Ising 3D di Butera e Comi fino all'ordine 25 circa, il bootstrap conforme per gli esponenti di Ising 3D, l'algoritmo di Newman e Ziff (2000), WHFast e REBOUND con la loro riproducibilità bit per bit, SPOCK (Tamayo 2020), la diagonalizzazione del kagome a 48 siti (Läuchli et al. 2019), e θ = 3/2 in d = 3 per i polimeri ramificati (Parisi–Sourlas; Brydges e Imbrie 2003).

## A. Le candidate

Le colonne della tabella sono: che cosa è un compito; da dove vengono gli ingressi; quanto costa un compito; come si ottiene lo stesso risultato su ogni macchina; con che cosa si confronta per validare; che cosa si pubblica; chi lo fa già; il rischio principale.

| # | Calcolo | Un compito | Ingressi | Costo | Determinismo | Validazione | Prodotto | Chi lo fa già | Rischio |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Chimica quantistica a geometria fissa (HF, DFT, semiempirica) | Una molecola | QM9, GDB, PubChem (pubblici) | Da minuti a ore; memoria che cresce come N^4 | Difficile: integrali con exp ed erf, SCF iterativo e autovalori. Servono funzioni corrette all'arrotondamento o una tolleranza | Energie di riferimento | Tabelle di proprietà | PubChemQC, OMol25, QuChemPedIA (chiuso), OD9 | Duplicato di dataset enormi |
| 2 | Hückel e Kekulé di tutti gli isomeri di fullerene | Un blocco della generazione (buckygen res/mod) | Generati da un seme | Millisecondi per isomero | Interi: polinomio caratteristico (Bareiss), Pfaffiano | Valori noti per C20–C100 | Atlante di invarianti | Programma "Fullerene" (Schwerdtfeger), House of Graphs | Scienza di nicchia, poco citabile |
| 3 | Enumerazione di isomeri e gabbie | Una classe di dimensione | Generati | Variabile | Interi | Successioni OEIS | Conteggi | Fullereni risolti da una formula esatta; benzenoidi con matrice di trasferimento | Già risolto o meglio fatto altrove |
| 4 | Enumerazioni 2D (camminate autoevitanti, poligoni, poliomini) | Una fetta della matrice di trasferimento | Generati | Ore, ma con decine o centinaia di GB | Interi, aritmetica modulare | Termini noti | Termini OEIS | Jensen, Clisby, Conway, Barequet | Non scomponibile in compiti piccoli; algoritmi da esperti |
| 5 | **Animali reticolari 3D con perimetro** | Un intervallo di sottoalberi di Redelmeier | Nessuno (solo parametri interi) | 30–60 min; meno di 1 MB | Solo interi, nessun float | A3(n) fino a 22, b3 fino a 18, identità (7) | Polinomi di perimetro, serie di percolazione | Fermo al 2011 (Luther, Mertens); conteggi amatoriali | Valore modesto; costi da misurare |
| 6 | Soglie di percolazione, Monte Carlo a interi | Un seme e una taglia di reticolo | Generati da un seme | Minuti | Interi (union-find, RNG a contatore) | Soglie note a 7–8 cifre | Righe della tabella delle soglie | Ziff, Deng, Mertens e altri | Errori sistematici di taglia finita; risultato solo statistico |
| 7 | Serie di Ising e Potts 3D | Un reticolo finito | Generati | Memoria grande | Interi | Ordini noti | Coefficienti | Butera e Comi; bootstrap conforme | Superato da metodi migliori |
| 8 | Mappe di stabilità dei sistemi multipli TESS | Un punto della griglia di parametri | NASA Exoplanet Archive | Da minuti a ore | Possibile senza libm (serie di Stumpff); caos: va riprodotto ogni bit | Sistemi noti stabili o instabili | Mappa per sistema | Molti articoli; SPOCK | Incertezze dei parametri dominano; verifica = ricalcolo |
| 9 | Orbite periodiche dei tre corpi | Una cella di condizioni iniziali | Generati | Ore, in precisione multipla | La ricerca è caotica; l'orbita trovata si certifica | Famiglie note | Catalogo | Liao (Shanghai), Dmitrašinović | Concorrente con un supercalcolatore |
| 10 | Diagonalizzazione esatta di cluster di spin | Un settore di simmetria | Generati | GB o TB oltre 40 spin | Float, o razionali molto lenti | Cluster piccoli | Spettri | Gruppi HPC | Non è parallelo semplice |
| 11 | Tabelle esatte di 3j, 6j e 9j | Un blocco di indici | Generati | Microsecondi | Razionali esatti | Formule chiuse | Tabelle | WIGXJPF, su richiesta | Inutile: si calcola al volo |
| 12 | Pila di sabbia e automi cellulari | Una griglia e un seme | Generati | Minuti | Interi | Esponenti noti in 2D | Statistiche | Molti | Giocattolo |
| 13 | Docking molecolare | Un ligando contro un bersaglio | PDB, ZINC (licenze varie) | Minuti | Float e ricerca stocastica | Affinità sperimentali | Classifiche | SIDock@home, World Community Grid | Saturo; senza laboratorio vale poco |
| 14 | Dati atomici o radiativi "ab initio" | Un atomo o una configurazione | Generati | Variabile | Float | Tabelle NIST | Tabelle | NIST, codici di settore | Duplicato di tabelle mantenute |

Un paragrafo per ciascuna:

1. **Chimica quantistica.** È la più "chimica" e la più spiegabile, ed è anche la più satura. Esistono dataset DFT su centinaia di milioni di molecole (PubChemQC, OMol25, a memoria) e QuChemPedIA@home ha già chiuso. Per il determinismo servono exp, erf e la funzione di Boys corretti all'arrotondamento, più una diagonalizzazione iterativa con ordine fisso: si può fare, ma con molto lavoro e per un prodotto che esiste già.
2. **Fullereni, Hückel e Kekulé.** Aritmetica esatta pulita: i fullereni sono planari, quindi il numero di strutture di Kekulé è un determinante intero (Kasteleyn), e la generazione di buckygen si divide in parti. Ma la tabella di invarianti topologici di 10^8 isomeri interessa a pochi, e gli isomeri chimicamente plausibili (IPR) piccoli sono già studiati.
3. **Isomeri e gabbie.** I conteggi dei fullereni hanno una formula esatta (arXiv:2304.01655); i benzenoidi si fanno con matrici di trasferimento che stanno male su un portatile. Non c'è un buco che il calcolo volontario possa riempire.
4. **Enumerazioni 2D.** In 2D vince la matrice di trasferimento, con memoria enorme, e i record (camminate a 79 passi, poliomini a 70 celle) sono di specialisti con algoritmi migliori. Cento portatili non battono un'idea migliore.
5. **Animali reticolari 3D.** Vedi la parte C. In 3D non esiste un metodo a matrice di trasferimento competitivo: il metodo migliore resta l'enumerazione esplicita di Redelmeier (lo dicono Luther e Mertens), che si spezza in milioni di sottoalberi indipendenti. È proprio il caso in cui la forza bruta distribuita è lo strumento giusto.
6. **Soglie di percolazione.** Seconda scelta; vedi la fine della parte C.
7. **Serie di Ising 3D.** Metodi a reticolo finito con memoria grande. Gli esponenti di Ising 3D oggi si conoscono molto meglio dal bootstrap conforme (a memoria), quindi qualche termine in più conta poco.
8. **Stabilità dei sistemi planetari.** È legata al primo progetto ed è spiegabile (il sistema "regge" per un miliardo di anni?). Si può fare senza libm: il passo kepleriano con le funzioni di Stumpff usa solo + − × ÷. Ma il caos rende ogni operazione significativa, le incertezze sui parametri dei pianeti dominano il risultato, e per controllarlo bisogna rifarlo tutto. Molti gruppi lo fanno già.
9. **Orbite dei tre corpi.** Ha il pregio di un certificato: un'orbita trovata si ricontrolla integrando un solo periodo. Ma servono precisione multipla e integrazioni lunghe, e il gruppo di Liao ne ha già trovate decine di migliaia con un supercalcolatore.
10. **Cluster di spin.** Il fronte (40–50 spin) richiede memoria distribuita con comunicazione: è l'opposto di "imbarazzantemente parallelo".
11. **Simboli 3j/6j/9j.** Si calcolano in microsecondi quando servono: una tabella distribuita non serve a nessuno.
12. **Pila di sabbia.** Determinismo perfetto, valore scientifico da esercizio.
13. **Docking.** Saturo (SIDock@home, World Community Grid), aritmetica a virgola mobile con ricerca stocastica, e un risultato che senza conferma sperimentale non si può citare.
14. **Dati atomici e radiativi.** Tabelle mantenute da istituti (NIST); un ricalcolo amatoriale sarebbe peggiore e non più utile.

## B. Punteggio e scelta

Ogni principio vale 0, 1 o 2. Uno 0 in "utilità" (5) o in "determinismo" (3) è eliminatorio, qualunque sia il totale.

| # | 1 parallelo e leggero | 2 ingressi pubblici | 3 determinismo | 4 validazione | 5 utilità | 6 sicurezza | 7 enciclopedia | Totale | Esito |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 5 Animali 3D | 2 | 2 | 2 | 2 | 1 | 2 | 2 | 13 | **Scelta** |
| 6 Percolazione MC | 2 | 2 | 2 | 1 | 1 | 2 | 2 | 12 | **Seconda** |
| 8 Stabilità planetaria | 2 | 2 | 1 | 1 | 1 | 2 | 2 | 11 | Valida, ma verificarla costa quanto calcolarla |
| 2 Fullereni Hückel | 2 | 2 | 2 | 1 | 0–1 | 2 | 1 | 10–11 | Nicchia |
| 4 Enumerazioni 2D | 0 | 2 | 2 | 2 | 1 | 2 | 1 | 10 | Non si spezza |
| 3 Isomeri | 1 | 2 | 2 | 2 | 0 | 2 | 1 | 10 | Eliminata (5) |
| 11 3j/6j | 2 | 2 | 2 | 2 | 0 | 2 | 1 | 11 | Eliminata (5) |
| 12 Pila di sabbia | 2 | 2 | 2 | 1 | 0 | 2 | 1 | 10 | Eliminata (5) |
| 14 Dati atomici | 2 | 2 | 1 | 2 | 0 | 2 | 2 | 11 | Eliminata (5) |
| 1 Chimica quantistica | 1 | 2 | 0 | 2 | 0 | 2 | 2 | 9 | Eliminata (3, 5) |
| 7 Ising 3D | 0 | 2 | 2 | 2 | 0 | 2 | 1 | 9 | Eliminata (5) |
| 9 Tre corpi | 1 | 2 | 1 | 1 | 0 | 2 | 2 | 9 | Eliminata (5) |
| 10 Spin | 0 | 2 | 1 | 2 | 0 | 2 | 1 | 8 | Eliminata (5) |
| 13 Docking | 2 | 1 | 0 | 1 | 0 | 2 | 1 | 7 | Eliminata (3, 5) |

Perché la 5 batte la 6 anche se sembrano alla pari. Nella 5 la parte nota della tabella si riproduce **esattamente**, cifra per cifra. Inoltre i risultati nuovi soddisfano identità che legano ogni campagna a numeri calcolati da altri. Nella 6 un errore sistematico (correzioni di taglia finita) può spostare una soglia senza che nessun controllo lo veda. Il "1" in utilità della 5 è un 1 vero: tre coefficienti in più di una serie della percolazione 3D non cambiano ciò che sappiamo di p_c (che il Monte Carlo conosce a 7 cifre). Riempiono però una tabella pubblica ferma da 15 anni e si possono citare come dati.

## C. Progetto: animali reticolari e percolazione sul reticolo cubico

### La scienza in una pagina

Si prende una griglia 3D infinita di cubetti e si riempie ogni cubetto a caso, con probabilità `p`. I cubetti pieni che si toccano per una faccia formano dei **grappoli**. Con `p` piccolo i grappoli sono piccoli. Sopra una soglia, `p_c ≈ 0.3116`, compare un grappolo infinito: è la **percolazione**, il modello del caffè che passa nella moka, dell'acqua nelle rocce porose, di un incendio in un bosco.

La forma di un grappolo, a meno di traslazioni, è un **animale reticolare**, che in 3D si chiama **policubo**: un tetramino del Tetris, ma con cubetti. Il **perimetro** `t` di un grappolo è il numero di cubetti vuoti che lo toccano. Un grappolo di forma data compare con probabilità `p^n (1−p)^t`: servono `n` cubetti pieni e `t` vuoti attorno. Basta quindi sapere **quanti animali esistono per ogni coppia (n, t)**, i numeri `g(n,t)`, per scrivere esattamente le grandezze della percolazione come serie in `p`. Per esempio, la dimensione media del grappolo `S(p) = Σ b(r) p^r`. I coefficienti `b(r)` sono interi; con abbastanza termini si stimano la soglia e l'esponente con cui `S` diverge.

I numeri `g(n,t)` si ottengono solo contando gli animali uno per uno, e crescono di circa 8 volte a ogni cubetto in più. Per questo ogni passo avanti costa un ordine di grandezza di calcolo, e ogni passo avanti si può spezzare in milioni di pezzi indipendenti. C'è una seconda verità utile: la somma su `t` dei `g(n,t)` è il numero totale di policubi, che altri hanno già contato fino a 22. Ogni nuova tabella deve quindi tornare, al numero esatto, con quei totali.

Per il lettore della wiki: "quanti modi ci sono di attaccare 20 cubetti", con il numero esatto di 16 cifre, e "che cosa c'entra con il caffè".

### Il record da estendere

| Grandezza (reticolo cubico semplice, animali fissi) | Noto oggi fino a | Fonte |
| --- | --- | --- |
| Polinomi di perimetro `g(n,t)` | n = 18 | Luther, Mertens 2011, Tabella 1 |
| Coefficienti `b3(r)` della dimensione media | r = 18 (b3(18) = 17795165832) | idem, Tabella 5 |
| Numero di policubi A3(n) | n = 22 | OEIS A001931 (Thompson 2024) |

La prima campagna porta i polinomi di perimetro a `n = 20` e la serie a `r = 21`. Le campagne successive, se c'è chi calcola, possono portare i polinomi a 21 e il conteggio a a(23).

### Che cos'è un compito

L'algoritmo di Redelmeier genera ogni animale esattamente una volta, come nodo di un albero: un animale di `n+1` cubetti è figlio di un solo animale di `n`. Fissata una **taglia di taglio** `k` (per esempio 10, con circa 8,3 milioni di animali), ogni animale grande discende da un solo animale di taglia `k`, il suo **prefisso**. I prefissi si numerano nell'ordine in cui l'algoritmo li visita. L'ordine è fissato dall'algoritmo stesso e non da una scelta del server.

Un compito è:

```json
{"engine":"lattice-core 0.1.0",
 "params":{"lattice":"sc","n_max":20,"split":10},
 "input":{"first":4812331,"count":160,"max_nodes":"900000000000"}}
```

Cioè: conta tutti gli animali di taglia da `split` a `n_max` che discendono dai prefissi da `first` a `first+count−1`, per taglia e perimetro. Non c'è nessun file da scaricare. Tutti i valori sono interi entro limiti fissati nel programma: `lattice` in un elenco chiuso (`sc`, più `sq` e `hc4` solo per la validazione), `n_max ≤ 24`, `6 ≤ split ≤ 12`, `count ≤ 10^6`. `max_nodes` è un tetto: se il compito lo supera, il motore si ferma in modo deterministico con stato `budget_exceeded`, e il server spezza il compito.

Il risultato, in JSON canonico (gli interi grandi come stringhe decimali, perché in JSON i numeri oltre 2^53 perdono cifre):

```json
{"algorithm":"lattice-core 0.1.0","params":{...},"input":{...},"status":"complete",
 "g":[{"n":10,"t_min":24,"counts":["160","0","..."]}, "..."],
 "prefix_totals":[["N_p","T_p"], "..."],
 "nodes":"812345678901"}
```

`g` è la tabella `g(n,t)` ristretta ai sottoalberi del compito. `prefix_totals` dà, per ogni prefisso, il numero di animali di taglia `n_max` (`N_p`) e la somma dei loro perimetri (`T_p`); serve ai controlli a campione. Dimensione: circa 20–40 KB. Il digest è lo SHA-256 del testo, come nel primo progetto.

### L'algoritmo, con l'aritmetica fissata

- **Griglia.** Un array di byte che contiene un cubo di lato `2·n_max+3`, con il cubetto di origine al centro. Le posizioni sono offset lineari: `+1` per x, `+L` per y, `+L²` per z. Con `n_max = 22` sono meno di 100 KB. Ogni byte tiene il numero di vicini che appartengono all'animale, più due bit: "nell'animale" e "proibito".
- **Regola di Redelmeier per gli animali fissi.** Il cubetto di origine è il più piccolo dell'animale nell'ordine (z, y, x). Sono proibite le celle con z < 0, oppure z = 0 e y < 0, oppure z = 0, y = 0 e x < 0. Le celle proibite non entrano mai nell'animale, ma **contano nel perimetro** se lo toccano.
- **Insieme dei non provati.** È una pila. Quando si aggiunge la cella `c`, i suoi sei vicini si esaminano nell'ordine −x, −y, −z, +x, +y, +z. Un vicino entra nella pila solo se non era già vicino dell'animale e non è proibito. Ogni cella tolta dalla pila si prova una sola volta lungo un ramo, come in Mertens 1990 e in Dodds. Questo ordine definisce la numerazione dei prefissi; il documento del motore lo fissa con un esempio completo per `n ≤ 4`.
- **Perimetro incrementale.** Si parte da `t = 0` con l'animale vuoto. Aggiungere `c` fa: `t := t − [c aveva almeno un vicino nell'animale] + #{vicini u di c, non nell'animale, che prima avevano zero vicini nell'animale}`. Solo somme e confronti di interi piccoli.
- **Ultimo livello in blocco.** Alla taglia `n_max − 1`, per ogni cella `u` della pila, l'animale con `u` ha perimetro `t − 1 + libero(u)`, dove `libero(u)` è il numero di vicini di `u` fuori dall'animale e con zero vicini nell'animale. Si incrementa `g[n_max][t − 1 + libero(u)]` senza scendere nella ricorsione. È la versione "un livello" del trucco di Dodds, che ne fa tre ma senza perimetro.
- **Contatori.** `u64` per ogni casella con `checked_add`; un traboccamento termina il compito con un errore, mai con un numero sbagliato. Le somme sui compiti si fanno in `u128` (con un intero arbitrario sul verificatore).
- **Regole del primo progetto, tutte valide.** Nessun I/O e nessun thread dentro un compito, nessun float da nessuna parte nel motore (quindi nessuna libm), ordine di visita fissato, versione e parametri dentro il risultato. Il programma riceve dal server solo interi entro limiti; nessun codice, nessun URL.
- **Una sola libreria per tutti.** Client, verificatore e test usano la stessa libreria `lattice-core`, di poche centinaia di righe e leggibile da chiunque. Una variante "solo conteggio" (il trucco a tre livelli di Dodds, senza perimetro) serve più avanti per a(23).

### Come si controllano i risultati

1. **Uguaglianza del digest** tra le copie, come nel primo progetto. L'aritmetica è solo intera, quindi la tolleranza non serve mai: due risultati diversi vogliono dire che uno è sbagliato.
2. **Controllo a campione dentro il compito.** Dopo la consegna il verificatore sceglie a caso uno o due prefissi del compito, ricalcola il loro sottoalbero (circa 1/160 del costo del compito) e confronta `N_p` e `T_p`. Controlla anche che la somma dei `N_p` sia uguale alla colonna `n_max` di `g` e che la somma dei `T_p` sia uguale a `Σ t·g(n_max,t)`. Chi inventa una parte dei prefissi viene scoperto con probabilità pari alla parte inventata, per ogni controllo.
3. **Identità globali, gratuite**, che il verificatore calcola sulla somma di tutti i compiti:
   - `Σ_t g(n,t) = A3(n)` per ogni `n ≤ 22`, contro A001931;
   - formula (7) di Luther e Mertens: `A3(n+1) = (1/(n+1)) Σ_{m≤n} m Σ_t g(m,t) C(t, n+1−m) (−1)^{n−m}`. Con i polinomi fino a 20 deve dare **esattamente** a(21) = 39269513463794006, calcolato da Thompson con un altro programma e senza perimetri. Questa identità mette alla prova proprio la distribuzione in `t`, cioè la parte nuova.

   Un'identità globale non dice quale compito è sbagliato; per questo servono 1 e 2. Però dice, con un costo quasi nullo, se la campagna nel suo insieme è giusta.
4. **Invarianza al taglio.** La stessa grandezza calcolata con `split` diversi deve dare totali identici. Questo controlla la numerazione dei prefissi.

Un risultato **non** si verifica molto più in fretta di quanto si calcola: non esiste un certificato compatto di un conteggio. Il controllo 3 compensa a livello di campagna e il 2 rende economico il sospetto sul singolo compito.

### Validazione con criteri fissati prima

Le soglie sono scritte qui, prima di qualsiasi calcolo. Il verdetto è "non autorizzato per i volontari" finché un solo criterio è mancato o non misurato.

| Prova | Criterio | Soglia |
| --- | --- | --- |
| V1 conteggi noti | A3(n) per n = 1…19, calcolati dal motore | 19 su 19 uguali a A001931 |
| V2 serie nota | b3(r) per r = 1…18, dai polinomi fino a n = 18 | 18 su 18 uguali alla Tabella 5 di Luther e Mertens |
| V3 polinomi noti | `g(n,t)` per n ≤ 18 contro i file di Mertens | Tutti uguali. **Se la pagina resta irraggiungibile, il criterio si dichiara "non misurato" prima di correre, e V2 più V5 lo sostituiscono.** |
| V4 altri reticoli | Quadrato: A001168 per n ≤ 20. Ipercubico 4D: A4(n) per n ≤ 12 (polinomi in d della Tabella 3 di Luther e Mertens, valutati in d = 4) | Tutti uguali |
| V5 identità (7) | Per ogni n ≤ 18 | Tutte esatte |
| V6 taglio | Totali per n ≤ 16 con split 6 e split 8 | Identici bit per bit |
| V7 piattaforme | 100 compiti su macOS arm64, Linux x86_64 e Windows x86_64 | 100 su 100 digest identici |
| V8 guasto iniettato | 20 risultati alterati a caso (un contatore +1, oppure un `t` spostato) | 20 su 20 scoperti dai controlli 2 o 3 |
| V9 costo | Velocità misurata su 3 macchine | Si pubblica la cifra; se il costo stimato di C1 supera 20.000 ore-core, C1 si ridimensiona prima di partire (vedi "Scala") |

I dati "visti" sono tutti di altri (OEIS, Luther e Mertens), quindi non si può barare sulle soglie: i numeri sono esatti o no. La prova "su dati mai visti" è la campagna stessa: a(21) via la formula (7) è il numero che nessun parametro può aggiustare.

### Scala e costi

Le stime partono da Thompson: il conteggio senza perimetro di n = 22 è costato al massimo circa 15.000 ore-thread su AWS. Tenere il perimetro e rinunciare a due dei tre livelli in blocco costa un fattore `F` stimato tra 10 e 40. È una stima, non una misura: V9 la sostituisce.

| Campagna | Cosa calcola | Ore-core stimate | Con chi | Risultato nuovo |
| --- | --- | --- | --- | --- |
| C0 prova | Polinomi fino a 18, conteggi fino a 19 | 40–170 | Il Mac di Giuseppe, un giorno | Nessuno: è la validazione (V1–V8) e il collaudo del coordinatore |
| C1 | Polinomi n = 19, 20 | 2.500–10.000 (×2 con due copie) | 20–50 volontari per qualche settimana; da solo, un Mac a 10 core in 1–3 mesi | `g(19,t)` e `g(20,t)`; b3(19), b3(20), b3(21) (il 21 con la formula (21) e il noto a(22)); conferma indipendente di a(20) e a(21) |
| C2 | Polinomi n = 21 | 20.000–80.000 | Circa 100 volontari per 1–3 mesi | `g(21,t)`; conferma indipendente di a(22) |
| C3 | Conteggio a(23), solo totale | circa 120.000 | Alcune centinaia di volontari per 2 mesi | **a(23) di A001931**, termine nuovo dell'OEIS; con C2 dà anche b3(22) |

Prodotti: un archivio Zenodo per campagna (CC BY 4.0) con tutti i risultati concordati e lo script di somma; una nota breve (per esempio "New perimeter polynomials and series for site percolation on the simple cubic lattice"); le pagine della wiki "Policubo", "Animale reticolare" e "Percolazione", con le tabelle e un grafico che mostra la serie che si avvicina alla soglia del Monte Carlo.

### Riuso del coordinatore: cosa cambia

Il coordinatore della fase 2 è quasi tutto riusabile. Una campagna è già "lista di compiti + motore + parametri", il report è già un testo opaco con il suo digest, le copie si confrontano per digest e il verificatore fidato è già il programma a riga di comando. Però è scritto attorno a TIC e settori. Le modifiche concrete, con i nomi del piano di fase 2:

1. **Tipo di campagna.** `compute_campaigns` riceve `kind text check (kind in ('transits','lattice'))`.
2. **Ingresso del compito.** In `compute_tasks`, `tic` e `sectors` diventano facoltativi. Si aggiungono `input text not null` (JSON canonico, specifico del tipo) e `input_key text not null`, e `unique (campaign_id, tic)` diventa `unique (campaign_id, input_key)`. Per i transiti, `input = {"tic":…,"sectors":[…]}`.
3. **Messaggio `Task`.** `tic` e `sectors` sono sostituiti da `kind` e `input` (grezzo). È un cambio di campo obbligatorio, quindi `PROTOCOL_VERSION` passa a 2 secondo la tabella di compatibilità del piano. Lo stesso vale per `CampaignTask` e `CampaignFile::validate`.
4. **`ResultSubmission`.** `files` e `missing_sectors` diventano propri del tipo (assenti per `lattice`). Le colonne `compute_assignments.files` e `missing_sectors` sono già nullable.
5. **Controllo della consegna.** `TaskSpec`, `check_submission` e `ReportEnvelope` diventano un'interfaccia per tipo. Per `lattice`: `algorithm` e `params` uguali alla campagna, `input` riportato identico, `status` in {`complete`, `budget_exceeded`}, nessun file. Il resto dei controlli (`TooLarge`, `DigestMismatch`, `BadTiming`) resta comune.
6. **Motori del client.** `ClientInfo.engine` (uno solo) diventa `engines` (elenco); la richiesta di un compito sceglie una campagna il cui motore è nell'elenco. Va adattato il significato di `engine_mismatch`.
7. **Segnali e candidati.** `compute_tasks.signals`, la verifica obbligatoria di ogni compito con segnale e `compute_candidates` restano dei soli transiti. Per `lattice` vale solo `verify_permille`; i controlli a campione e le identità globali li fa il verificatore fuori dal sito.
8. **Esportazione per il verificatore.** Nuovo `GET /api/v1/compute/campaigns/{name}/results?after=…`, solo con token da verificatore e paginato: restituisce i report concordati così come sono, perché la somma si faccia sul Mac del verificatore. Il sito continua a non calcolare nulla.
9. **Statistiche e testi.** `MeResponse.stars_analysed` diventa `tasks_done` più un conteggio per tipo; i testi "stelle analizzate" diventano propri del tipo. Le regole di linguaggio su candidati e segnali non riguardano `lattice`.
10. **Client.** `work` sceglie il motore dal `kind`; `fetch` e le regole sul bucket TESS restano dei soli transiti; un compito `lattice` non apre connessioni oltre a quella col sito. Il nome `naturae-transits` e il crate `transit-protocol` vanno rinominati in qualcosa di generico (per esempio `naturae-compute`), insieme al vendoring nel sito (D6).
11. **Limiti.** `MAX_REPORT_BYTES` deve ammettere circa 64 KB. Un campo facoltativo `est_seconds` nel compito permette al client di mostrare la durata attesa.

Le modifiche 2, 3 e 6 sono economiche se si fanno **adesso**, prima che la fase 2 congeli la versione 1 del protocollo. Più tardi costano una versione 2 con il periodo di convivenza di 30 giorni. È una decisione per Giuseppe (sotto).

### Rischi

- **Valore scientifico modesto.** È il dubbio principale. Le serie di bassa densità in 3D servono soprattutto come controllo indipendente di Monte Carlo e teorie; tre o quattro termini in più migliorano poco le stime. Il risultato è solido e citabile come dato, non come scoperta.
- **Costi non misurati.** Il fattore `F` tra 10 e 40 è una stima. Se è peggio, C1 resta fattibile (la fa anche un solo Mac); C2 e C3 slittano.
- **Concorrenza.** Rote ha commentato il programma di Dodds nel 2025, una comunità amatoriale ha già un sistema distribuito per i policubi, e Mertens potrebbe avere dati non pubblicati. Qualcuno potrebbe arrivare prima ad a(23). Rimedio: scrivere a Mertens e a Rote prima di C1; per C3, eventualmente, collaborare invece di correre.
- **Pochi volontari.** C1 funziona anche con il solo Giuseppe; C2 e C3 no. Il progetto deve dire apertamente fin dove arriva con quanti.
- **Errore sottile nell'ordine di Redelmeier o nel perimetro.** È il tipo di errore che V1–V6 prendono quasi tutto, perché i numeri noti sono esatti.

### La seconda scelta: soglie di percolazione con Monte Carlo a interi

Un compito è un seme e una taglia `L`. Si usa l'algoritmo di Newman e Ziff: si riempiono i siti in un ordine casuale (Fisher–Yates con un generatore a contatore tipo splitmix64 e scarto per avere interi senza distorsione), si mantengono i grappoli con union-find e si registra il numero di siti a cui compare un grappolo che avvolge il toro. Tutto è intero, quindi i risultati sono identici bit per bit. Il prodotto di un compito è un istogramma di interi; l'analisi (convoluzione binomiale e fit di taglia finita) la fa il verificatore in virgola mobile, fuori dal confronto dei digest. La validazione è sui valori noti: cubico di sito 0.3116077(2), di legame 0.24881182(10), quadrato di sito 0.592746…, tutti da riprodurre entro 2σ. Gli obiettivi sono i reticoli della tabella pubblica noti a 3–4 cifre (4D con terzi vicini, bcc 5D…). È più spiegabile e riempie una tabella che molti leggono. Perde però contro la proposta su tre punti: il risultato è statistico e nessuna identità lo controlla, gli errori sistematici richiedono esperienza, e molti di quei reticoli interessano poco e si potrebbero fare anche su una sola workstation.

## Decisioni per Giuseppe

1. **Quale progetto.** Animali reticolari (proposta), soglie di percolazione (seconda), oppure nessun secondo progetto finché il motore dei transiti non è autorizzato per i volontari.
2. **Quando generalizzare il protocollo.** Adesso, nel piano di fase 2 (modifiche 2, 3 e 6: poco lavoro, nessuna versione 2), oppure dopo il test chiuso dei transiti (protocollo 2 e convivenza di 30 giorni).
3. **Chi contattare prima di C1.** Stephan Mertens (Magdeburgo), per i dati del 2011 e come referente scientifico (il ruolo che per i transiti ha il docente di astrofisica); Günter Rote; Dodds e Thompson, per a(23). Serve il tuo nome e la tua decisione su collaborare o procedere da soli.
4. **Quante copie.** Due copie per compito (sicuro, metà della velocità), oppure una copia più controlli a campione e identità globali (il doppio dei risultati, e un errore si scopre a fine campagna).
5. **Fin dove andare.** Fermarsi alla fisica (C1, forse C2) oppure puntare anche al record a(23) (C3, che ha senso solo con alcune centinaia di volontari).
6. **Crediti.** Per un conteggio esatto, "chi trova" non esiste: tutti i volontari nei ringraziamenti e nell'archivio Zenodo; coautori solo chi verifica o analizza. Va confermato.

## Misure del 2026-12-10

Sezione aggiunta dopo la prima versione del motore (`crates/lattice-core`, branch `lattice-engine`; dettagli e tabelle complete nel suo `README.md`). Il testo sopra resta com'era: qui ci sono le misure e le correzioni. Macchina: Apple M6 (2 core "Super", 4 performance, 6 efficienza), 32 GB, macOS 27.2.1, condivisa con altri lavori (carico medio fra 10 e 99 durante le prove). Tutti i tempi sono **secondi di CPU utente** (`/usr/bin/time`), non tempo reale; anche il tempo di CPU varia col carico di circa ±20 %, quindi i confronti sono fatti fianco a fianco.

### Costi misurati

- **Velocità.** Con l'ultimo livello in blocco, come descritto sopra: 5,3–6,0 ns per animale su `sc`, costante da n = 12 a n = 16. Il motore ora conta in blocco gli **ultimi due livelli, perimetro compreso** (vedi correzione 4): fianco a fianco, n = 14 passa da 143 a 104 s di CPU (3,6 ns per animale), n = 13 da 20,0 a 14,5–15,3 s, cioè 1,3–1,4 volte più veloce; il solo conteggio è 2,5–3,4 volte più veloce.
- **C0** (polinomi fino a 18): **100–135 ore-core** (sopra: 40–170).
- **C1** (una corsa con `n_max = 20`, che dà le righe 19 e 20 insieme): **5.800–8.400 ore-core** per una copia, 11.600–16.800 con due copie: sotto la soglia di 20.000 di V9 in entrambi i casi (sopra: 2.500–10.000). Altro hardware aggiunge il suo fattore (circa ±30 % fra portatili recenti).
- **Fattore `F`.** Con la cifra di Thompson citata sopra (n = 18 in 5,3 ore-thread su un Mac mini M1) e C0 misurato qui, `F ≈ 19–25` su macchine diverse (sopra: 10–40, stimato; con un solo livello in blocco era 27–33). A parità di macchina è un po' più alto.
- **Verificatore.** L'identità (7) in `i128` non trabocca: per `sc` fino a n = 22 il termine più grande è circa 10^22, contro 1,7·10^38. Il verificatore ora somma comunque con interi a precisione arbitraria scritti nel crate (nessuna dipendenza nuova), così nessuna tabella può farlo fallire.

### Correzioni alla proposta

1. **Errore nella descrizione dell'algoritmo ("Insieme dei non provati").** La pila dei non provati è condivisa lungo il ramo: un discendente che toglie celle della parte ereditata ci scrive sopra le proprie. Senza un passo di ripristino il genitore ritrova la sua parte della pila alterata e l'enumerazione è sbagliata. Serve la seconda pila di Dodds: ogni cella tolta si conserva dopo il suo sottoalbero, e un nodo esaurito ripristina da lì la propria parte della pila prima di tornare al genitore. Il motore lo fa (doc di `src/engine.rs`); la descrizione sopra lo omette.
2. **Dimensione del risultato.** Con `count ≤ 10^6` e un elemento di `prefix_totals` per prefisso un risultato può arrivare a circa 30 MB, non a 20–40 KB. Ora il numero di prefissi per compito ha un tetto che dipende dai parametri (`max_count`), scelto perché il risultato più lungo possibile stia in 64 KiB; il caso peggiore è calcolato esattamente e provato byte per byte. Per `sc`, `n_max = 20`, `split = 10` il tetto è 1.020 prefissi (caso peggiore 65.494 byte); i risultati reali delle prove sono stati al massimo 25–27 KB. Il compito d'esempio (160 prefissi) va bene.
3. **Compiti di lunghezza molto diversa.** Con un numero fisso di prefissi per compito il tempo varia molto: a n = 16 da 8,8 a 173 s (mediana 21). Un pianificatore deterministico taglia l'elenco dei prefissi in intervalli consecutivi di lavoro stimato uguale; la stima di ogni prefisso è il suo `N_p` in una corsa più piccola (la "sonda"). Con la stessa campagna pianificata: da 5,95 a 41,7 s (mediana 22,7, 95° percentile 29,8). A n = 15: da 3,8 a 10,3 s, contro 3,9–40,7. Il piano è funzione pura dei suoi parametri e ha il suo SHA-256.
4. **Un solo livello in blocco.** La versione a due livelli col perimetro è possibile: aggiungere una cella `u` cambia il "libero" di una cella non provata solo se le due sono a distanza 2 (il reticolo è bipartito), e non cambia quello delle celle nuove. Il risultato è identico bit per bit (stessi report, stesso digest fissato nei test).
5. **Numero minimo di compiti.** Con il tetto sui prefissi, C1 con `split = 10` ha almeno 8.133 compiti e C0 almeno 7.548.

### Pianificazione raccomandata

- La qualità del piano dipende dalla distanza fra `n_max` e la sonda, quasi non dalla profondità: il compito più lungo rispetto alla media è 1,1–1,2 volte con distanza 1, 1,3–1,4 con distanza 2, 1,7 con 3, 2,1 con 4, 2,6–2,7 con 5, e 5–6,6 con un numero fisso di prefissi. Una sonda a distanza `g` costa circa `7,5^−g` della campagna.
- Una campagna finita è già una sonda: gli `N_p` dei suoi report sono esattamente le stime, e danno lo stesso piano bit per bit.
- **C0:** `split = 10`, sonda a n = 14 (circa 100 s di CPU), 9.199 compiti di 40–55 s in media, il più lungo circa 2 volte la media. `split = 10` e non 8 perché i report di C0 facciano da sonda a C1.
- **C1:** `split = 10`, sonda = i report verificati di C0 (distanza 2, nessun costo in più), circa 10.000–11.000 compiti di 0,55–0,8 ore-core, il più lungo circa 1,3–1,5 volte la media.
- Il prefisso più pesante (sempre il primo) a C1 vale circa 0,4–0,5 di un compito (estrapolato): non serve tagliarlo. Se servisse, il pianificatore sostituisce un prefisso pesante con i suoi discendenti di taglia `split + 1` o `+ 2`, che sono un blocco consecutivo nella loro numerazione: nessun campo nuovo nel compito né nel risultato, ma la campagna avrebbe due valori di `split`, e la regola "params uguali alla campagna" della modifica 5 dovrebbe ammetterli.

### Guasti iniettati (V8) e numero di copie

34 guasti singoli in un report (o nell'elenco dei compiti) di una campagna corretta, ciascuno passato a tutti i controlli: busta (digest e forma), controlli interni, ricalcolo a campione, digest di una seconda copia, copertura degli intervalli, totali A(n), identità (7) e b(r). Tutti sono presi da almeno un controllo, ma **cinque sfuggono a ogni controllo possibile con una sola copia**: i cambiamenti di una riga `n` che lasciano uguali i suoi momenti `Σ_t g(n,t) C(t,j)` per `j = 0…n_max+1−n` (per la riga più alta bastano conteggio e media, per esempio `+1, −2, +1`), e gli `N_p`, `T_p` spostati fra prefissi. Il motivo è che l'identità (7) e i `b(r)` vedono ogni riga solo attraverso quei momenti. Quindi con una copia ogni guasto in una riga che cambia un `A(n)` o un `b(r)` viene scoperto, ma i polinomi stessi sono controllati solo fino a quei momenti: le righe nuove di C1, `g(19,t)` e `g(20,t)`, solo in conteggio, media e (la 19) varianza. Il controllo a campione descritto sopra (ricalcolare un prefisso e confrontare `N_p` e `T_p`) non vede nulla delle righe intermedie. È un elemento per la decisione 4, non una decisione: se i polinomi sono un risultato da pubblicare, una copia più i controlli globali non basta per loro.
