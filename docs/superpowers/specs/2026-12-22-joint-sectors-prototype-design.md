# Prototipo: ricerca su più settori insieme

Data: 2026-12-22, ore 22:20 UTC. Scritta **prima** di misurare qualunque cosa con il prototipo. Segue la diagnosi `validation/diagnosis/shallow-0.5/` (pull request 10): i transiti da 500 ppm persi a 7 e 12 giorni sono al limite del rumore di un settore, e due settori darebbero circa 1,4 volte il rapporto segnale/rumore.

## Cosa si costruisce

Un prototipo, non una versione del motore. L'algoritmo resta `transit-core 0.5.0` e il rapporto di `analyze` non cambia.

- Ogni settore si prepara come oggi (`prepare_sector`: taglio di qualità, normalizzazione, mediana mobile, taglio a 5 sigma).
- Le curve pulite si mettono in fila nel tempo, in una curva sola.
- Su quella si fa la ricerca periodica di oggi (`search_both`, griglia dei periodi dalla durata complessiva), con la soglia `periodic_snr_min`, il controllo dei due eventi e i controlli da binaria di `vet_periodic`. Si salta solo il controllo della variazione legata all'orbita, che chiede la curva non pulita di un settore solo.
- Ricerca coerente: la fase deve tornare da un settore all'altro. Con settori lontani due anni la griglia dei periodi diventa molto più fitta, e il tempo di calcolo si misura.

## Dati (tutti già usati, quindi niente vale come prova)

Le stelle di cui sono già scaricati due settori: 28 con i settori 14 e 40, 20 con i settori 1 e 27, 1 con 25 e 40. Sono stelle dei campi non filtrati e degli elenchi già giudicati.

- **Iniezioni**: sulle stelle "quiete" in entrambi i settori (niente segnalato da 0.5 in nessuno dei due e fattore di rumore ≤ 2 in entrambi). Transiti trapezoidali come in `validate inject`, stessa P e stesso t0 in tutti e due i settori, profondità 300 e 500 ppm, periodi 7 e 12 giorni, seme 1. Ritrovato: periodo entro le regole di `validate inject` (la P iniettata, non metà né doppio). Confronto: lo stesso transito cercato nel settore più recente da solo, con la 0.5.
- **Falsi allarmi**: le stesse 49 stelle senza iniezione. Si contano i segnali periodici senza avviso da binaria con la ricerca congiunta, accanto a quelli della 0.5 su ciascun settore da solo.
- **Tempo** di calcolo per stella, congiunto e per settore, su questo Mac.

## Regola, fissata ora

Il prototipo merita una nota di progetto vera (una 0.6 da provare su dati nuovi) solo se, su questi dati:

1. a 500 ppm, 7 e 12 giorni insieme, ritrova almeno 25 punti percentuali in più del settore singolo;
2. i segnali senza avviso per stella non superano la somma di quelli dei due settori da soli con la 0.5;
3. il tempo per stella resta sotto i 120 secondi su questo Mac con 10 processi in parallelo (oggi un settore costa circa 5 secondi).

Altrimenti si riportano solo i numeri misurati e il perché.

## Seconda prova: settori consecutivi (aggiunta il 2026-12-22 alle 23:20 UTC, prima di misurare)

La prima prova (settori lontani due anni) non rispetta la regola: `validation/diagnosis/joint-sectors-prototype/`. Si prova lo stesso codice su **settori consecutivi**, dove la griglia dei periodi resta vicina a quella di un settore.

Dati, tutti stelle di elenchi già usati, quindi niente vale come prova: le 100 stelle del campo del settore 40 (`validation/targets/field-s40.csv`), con il loro settore 41 scaricato ora dal bucket pubblico, dove c'è. Le curve del settore 41 di queste stelle non sono mai state analizzate, ma le stelle sì, e qui non si giudica nessuna versione.

Stesse misure della prima prova: iniezioni a 300 e 500 ppm, 7 e 12 giorni, seme 1, sulle stelle quiete in tutti e due i settori; segnali senza avviso sulle stelle senza iniezione; tempo per stella.

Regola, fissata ora, come la prima:

1. a 500 ppm, 7 e 12 giorni insieme, almeno 25 punti percentuali sopra il secondo settore da solo;
2. segnali senza avviso con la ricerca congiunta non più della somma dei due settori da soli;
3. tempo per stella sotto i 120 secondi su questo Mac con 10 processi in parallelo.

**Correzione dei dati (23:15 UTC, prima di vedere i risultati):** il settore 41 ha la curva a 2 minuti per 7 delle 100 stelle soltanto. Si aggiungono allo stesso modo i campi già usati dei settori 14 (con il 15: 46 stelle) e 27 (con il 28: 53 stelle). Il settore "da solo" del confronto è il secondo di ogni coppia (15, 28, 41). La regola non cambia.
