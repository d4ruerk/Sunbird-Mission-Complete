# Changelog — Mission Complete v1.0.0 (Revisione Completa)

Elenco completo dei bug critici e secondari risolti, dell'apertura diretta nel browser per i pulsanti **Donations** e **GitHub**, della rimozione dei solver CAPTCHA e del camuffamento umano sempre attivo in entrambe le modalità (**Ban Prevention ON** e **OFF**).

## A. Bug Critici di Compatibilità API Sunbird & Runtime (1–15)

1. **`readSetting()` ignorava l'oggetto live `settings` di `phoenix.settings.define()`**: cercava `phoenix.settings.get()` / `.values` (inesistenti in Sunbird), mantenendo sempre i default.
2. **Firma errata di `phoenix.discord.request()`**: chiamato come `(method, path, body)` invece di `(path, { method, body })`.
3. **Parsing errato di `FetchResponse`**: `res.text()` e `res.json()` in Sunbird sono sincroni e `res.json()` lancia su risposte vuote/204.
4. **Race condition all'avvio con il client HTTP Discord**: aggiunto `waitForDiscordReady()` con backoff progressivo prima della prima scansione.
5. **Mancata prenotazione sincrona in `dispatchQuestInBackground()`**: causava avvii duplicati e sforamento dei limiti di concorrenza.
6. **Doppia scansione sovrapposta all'avvio**: `startBackgroundLoops()` lanciava contemporaneamente `questScanLoop()` e `triggerScanSoon(0)`.
7. **Parametro `platform` errato su `/claim-reward` su mobile**: `platform: 2` equivaleva a PlayStation; ora usa `0` (`CROSS_PLATFORM`) o `rewards_config.platforms[0]`.
8. **Campo `platform` non valido nel payload di `/enroll`**: rimosso.
9. **Icona `addHeaderButton` incompatibile**: sostituita la stringa `<svg>` con drawable `res://` (`res://ic_mana_trophy` / `res://ic_mana_checkmark_large`).
10. **`phoenix.ui.choose()` troncava le missioni a 3 bottoni**: rimosso `message` per aprire la lista scorrevole completa.
11. **Codice DOM browser inesistente in QuickJS**: rimossi `document`, `MutationObserver`, `HTMLElement`, `setInterval`, `setTimeout`; sostituiti con `phoenix.ui.addUserPanel()`.
12. **Rimozione coerente di tutta la logica CAPTCHA automatica**: eliminati CapSolver, 2Captcha, Anti-Captcha, NopeCHA, `captchaApiKey`, cache token e retry; notifica pulita per azione manuale.
13. **Permessi mirati (`// @permissions discord http`)**: nessuna chiamata `phoenix.fetch`, `http` dichiarato esclusivamente per consentire a `phoenix.ui.openUrl()` di aprire link esterni nel browser.
14. **Supporto `PLAY_ACTIVITY` rotto**: invia `stream_key: "call:0:1"` senza scartare la missione se `application_id` è assente.
15. **Blocco `finally` di `runGameQuest()` fragile**: usa `invokeDiscordMethod()` in `try/catch` e salta il terminal heartbeat su rifiuto 401/403.

## B. Selezione, Eleggibilità ed Esecuzione Missioni (16–30)

16. **Picker manuale bloccato da `Orbs Only`**: in modalità manuale permette di selezionare qualsiasi missione supportata.
17. **Validazione timestamp fragile**: `isQuestExpired` e `isRewardExpired` validano il formato prima di `Date.parse()`.
18. **Parsing numerico progresso incompleto**: `getTaskProgressSeconds` gestisce anche valori numerici serializzati come stringa.
19. **Ordine di preferenza video non coerente con la piattaforma**: preferisce `WATCH_VIDEO` su desktop e `WATCH_VIDEO_ON_MOBILE` su mobile.
20. **Invio di timestamp video duplicati o ≤ precedente**: aggiunto guard `if (nextTimestamp <= currentSec)`.
21. **Sforamento del margine video lato server**: avanzamento limitato a `VIDEO_MAX_STEP_ADVANCE_SEC` (10s).
22. **Mancato rilevamento stallo nelle missioni video**: aggiunto contatore `stalledUpdates`.
23. **Avanzamento locale fittizio in `runGameQuest()`**: stima locale usata solo se il server omette completamente `progress`.
24. **Heartbeat extra dopo il completamento**: aggiunto `break` immediato al raggiungimento del target.
25. **Gestione incompleta di `join_operator === "and"`**: rivaluta `selectSupportedTask(quest)` ad ogni iterazione.
26. **Controllo `readyToClaim` su stato stantio**: verifica il completamento effettivo di tutti i task richiesti.
27. **Errore 400 "already enrolled" gestito come fallimento**: ora aggiorna `enrolled_at` e prosegue.
28. **Riscatto tentato su ricompense scadute**: aggiunto controllo `isRewardExpired(quest)` in `claimQuestReward()`.
29. **Blocco permanente di `manualEnrollNeeded` / `manualClaimNeeded`**: convertiti in `Map` con TTL di 30 minuti.
30. **Crescita illimitata di `skippedQuestMap`**: aggiunto pruning periodico con TTL (6h) e limite massimo (`200`).

## C. Rate Limiting, Circuit Breaker & Gestione Errori (31–38)

31. **Circuit breaker troppo aggressivo sul primo 429**: scatta solo dopo 3 risposte 429 consecutive o `retry_after >= 60s`.
32. **Accesso a `res.headers` inesistente in Sunbird**: legge direttamente `data.retry_after`.
33. **Mutazione stato globale da generazione scaduta**: verifica `isActiveGen(gen)` subito dopo `await`.
34. **Distinzione tra HTTP 401 e 403**: espone `forbidden: true` per saltare subito i 403 senza ritentare.
35. **Reset di `enrollmentBlockedUntil`**: azzerato alla scadenza o rimozione del blocco.
36. **Sicurezza su `phoenix.sleep()`**: clamp sotto il limite di 1 ora di Sunbird + gestione eccezioni.
37. **Race condition su `pendingScanToken`**: ripulito sempre nel blocco `finally`.
38. **Ricorsione su `runQuestScan()`**: sostituita con ciclo iterativo `do { ... } while (rescanRequested)`.

## D. Auto-Nitro & Cambio Account (39–44)

39. **Validazione date in `getNitroExpirationState()`**: controllo formato prima di `Date.parse()`.
40. **Protezione rate-limit in `checkAndRedeemAutoNitro()`**: salta se circuit breaker o cooldown globale sono attivi.
41. **Fallback lettura saldo Orbs**: supporta `balance`, `virtual_currency_balance`, `orbs` e `amount`.
42. **Reset incompleto su `onAccountSwitch`**: unificato in `resetTransientState()`.
43. **Cleanup incompleto in `onUnload`**: rimuove esplicitamente `userPanelHandle`, `headerButtonHandle`, `commandRemover` e `accountSwitchRemover`.
44. **Storage cooldown non validato**: `safeStorageGetNumber()` scarta valori corrotti o `NaN`.

## E. UI, Comandi Slash, Impostazioni & Qualità Codice (45–50)

45. **Bug off-by-one in `normalizeChooseIndex`**: controllo rigoroso `Number.isInteger(idx) && idx >= 0 && idx < length`.
46. **Pulsanti Donations e GitHub ora aprono direttamente il browser**: usa `phoenix.ui.openUrl(url)` con validazione `https://` invece di copiare negli appunti.
47. **Comando `/finish` più sicuro**: gestisce `isUnloaded`, picker già aperto e fallback `toast` se `ctx.reply` non è presente.
48. **Aggiornamento finale al 100% perso per throttling**: forzato quando `ratio >= 1` o `force === true`.
49. **Formattazione durata `>= 60 minuti`**: formatta `H:MM:SS` per durate lunghe.
50. **Coerenza UI su cambio impostazioni**: `enforceConcurrencyLimits()` e `onChange` aggiornano subito il `UserPanel`.

## F. Pacing & Camuffamento Umano Sempre Attivo (51–65)

51. **Velocità video superiore a `1.0x`**: rimossa ogni accelerazione innaturale; indipendentemente da Ban Prevention ON/OFF il video avanza rigorosamente ≤ `1.0x` con micro-pause casuali.
52. **Heartbeat troppo rapidi**: unificati al ritmo reale del client Discord (~20–25.5s gaussiani) in entrambe le modalità.
53. **Avvio istantaneo dopo `/enroll`**: ritardo umano di avvio sessione (`launchDelay`: 4.5–12s) sempre attivo.
54. **Stall falso-positivo su `PLAY_ON_DESKTOP`**: alzato `MAX_STALLED_UPDATES` a 6.
55. **Rimozione fasce orarie rigide (08:30–23:30)**: Ban Prevention opera 24/7, limitandosi all'attesa di 24h per nuove missioni (quelle vecchie partono subito) e alla concorrenza.
56. **Limiti di concorrenza e stagger naturale**: `1 video + 1 gioco` con Ban Prevention ON e `1 video + 2 giochi` con Ban Prevention OFF, con avvii paralleli scaglionati (10–24s).
57. **Loop infinito su errori HTTP 400/403/404 in `/claim-reward`**: ricompense non riscattabili messe in `skippedQuestMap` (TTL 6h).
58. **Loop infinito su errori HTTP 400/404 in `/enroll`**: missioni non iscrivibili messe in `skippedQuestMap` (TTL 6h).
59. **Selezione manuale bloccata da skip/CAPTCHA precedenti**: selezionare dal picker azzera i flag in `skippedQuestMap` / `manual*Map`.
60. **Errore silenzioso in `fetchQuests()`**: distingue tra errore API e account con 0 missioni.
61. **Regressione progresso su risposte fuori ordine**: `mergeUserStatus()` mantiene `Math.max(prevVal, newVal)`.
62. **Doppia attesa di readiness all'avvio**: `waitForDiscordReady()` deduplicato tramite `sharedReadyPromise`.
63. **Chiamate billing inutili durante cooldown Auto-Nitro**: controllo cooldown prima di interrogare `/billing/subscriptions` e `/entitlements`.
64. **Troncamento titoli lunghi nella UI nativa**: aggiunto `truncateText()` sicuro su Unicode/emoji.
65. **Outlier estremi in `gaussianRandom()`**: protetto `Math.log(u)` contro `u <= 1e-7`.

## G. Audit Profondo — 50 Ulteriori Bug Critici e Secondari Risolti (66–115)

66. **Apertura link nel browser tramite `phoenix.ui.openUrl()`**: `openExternalUrl()` apre direttamente Donations (`https://ko-fi.com/d4ruerk`) e GitHub (`https://github.com/d4ruerk/Sunbird-Mission-Complete`) nel browser di sistema anziché copiarli.
67. **Permesso `http` mancante per `phoenix.ui.openUrl` off-Discord**: aggiunto `http` in `// @permissions discord http` (zero `phoenix.fetch` utilizzati).
68. **Validazione schema URL in `openExternalUrl()`**: accetta esclusivamente URL `https://`.
69. **Descrizioni pulsanti Donations/GitHub fuorvianti**: aggiornate per indicare l'apertura nel browser.
70. **Diagnostica runtime incompleta**: aggiunti check per `ui.openUrl` e `storage.get` in `logRuntimeDiagnostics()`.
71. **`mergeUserStatus()` non estraeva payload annidati `data.user_status`**: ora supporta sia risposte piatte che `{ user_status: { ... } }` da `/enroll`, `/video-progress` e `/heartbeat`.
72. **Missioni future (`starts_at > Date.now()`) avviate con Ban Prevention OFF**: aggiunto `isQuestNotStarted()` in `evaluateQuestEligibility()` per evitare 400 e skip di 6h.
73. **`enforceConcurrencyLimits()` conteggiava anche quest già marcate in `cancelledQuestIds`**: introdotto `countActiveInSet()` per evitare cancellazioni in eccesso su toggle rapidi.
74. **`enforceConcurrencyLimits()` usava `activeQuestIds.size - cancelledQuestIds.size`**: corretto conteggiando solo gli ID attivi non cancellati nelle lane video/gioco.
75. **Quest `claim_only` occupavano uno slot `maxTotal` in `runQuestScan()`**: ora `remainingTotalSlots` conta solo le lane attive video+gioco.
76. **Race condition dopo `staggerMs` in `dispatchQuestInBackground()`**: rivaluta i limiti di concorrenza (`maxTotal`, `maxVideos`, `maxGames`) dopo lo stagger prima di avviare la missione.
77. **Race condition nel picker manuale (`openManualFinishPicker`)**: ricontrolla `activeQuestIds.has(chosen.quest.id)` dopo `await phoenix.ui.choose()` se una scansione in background ha già avviato la stessa missione.
78. **Overwrite di `isPickerOpen` su cambio account**: `finally` azzera `isPickerOpen` solo se `isActiveGen(gen)` è ancora valido.
79. **Race condition in `triggerScanSoon(0)`**: usa `<` invece di `<=` su `pendingScanTargetAt` quando `Date.now()` non è ancora avanzato.
80. **`rescanRequested` residuo dopo fallimento di `fetchQuests()`**: azzerato nel blocco `finally` di `runQuestScan()`.
81. **Loop `discordRequest()` non ricontrollava cooldown/circuit breaker riattivati da altre quest**: ciclo di attesa fino a 3 passaggi prima di inviare la richiesta.
82. **Sessione stantia dopo HTTP `401`**: resetta `sharedReadyPromise` e `sharedReadyGen` su `401`.
83. **`readRetryAfterSeconds()` vulnerabile a stringhe o valori anomali/zero**: converte stringhe numeriche e applica clamp `[1, 3600]`.
84. **`invokeDiscordMethod()` passava `body: null` su GET/DELETE**: omette `body` quando `null`/`undefined` o su metodi GET/DELETE.
85. **`normalizeDiscordResponse()` su HTTP 204 o pagine HTML di errore (502/503)**: salta il parsing JSON su `status === 204` e verifica che il testo inizi con `{` o `[`.
86. **`getQuestTitle()` accettava stringhe composte solo da spazi**: applica `.trim()` prima del fallback su `game_title` / `application.name`.
87. **`getOrbAmount()` ignorava il campo `quantity` e valori non finiti**: verifica `Number.isFinite()` e supporta `r.quantity` per ricompense `VIRTUAL_CURRENCY`.
88. **`getClaimPlatform()` accettava `NaN` o numeri negativi**: valida `Number.isInteger(p) && p >= 0`.
89. **`areAllRequiredTasksSupported()` e `getSupportedTasks()` non verificavano `Number.isFinite(task.target)`**: aggiunto controllo su target non finiti.
90. **`selectSupportedTask()` in modalità `"or"` ignorava un task già completato**: restituisce subito il task già `done` per finalizzare senza rifare un secondo task.
91. **Controllo `allDoneForAnd` incompleto in `executeSingleQuest()`**: introdotto `areAllRequiredTasksDone(quest)` su tutti i task richiesti.
92. **`parseTimestampMs()` non supportava epoch numerici**: unificato il parsing per stringhe ISO e timestamp numerici finiti.
93. **Mancato controllo scadenza/not-started prima di `POST /enroll`**: ricontrolla `isQuestExpired` e `isQuestNotStarted` dopo `enrollDelay`.
94. **Mancato controllo scadenza ricompensa prima di `POST /claim-reward`**: ricontrolla `isRewardExpired` dopo `claimDelay`.
95. **Clock skew all'indietro in `runVideoQuest()`**: se `Date.now() < stepStartMs`, usa `plannedSec` come fallback sicuro invece di avanzare di 0.5s arbitrari.
96. **Blocco negli ultimi decimi di secondo in `runVideoQuest()`**: chiude esattamente su `target` quando `remaining <= 0.1` o `<= 1.0` senza restare bloccato sotto soglia.
97. **Possibile spin-loop CPU su `nextTimestamp <= currentSec` in `runVideoQuest()`**: incrementa `stalledUpdates` ed esce oltre `MAX_STALLED_UPDATES`.
98. **Doppio `POST /video-progress` finale identico**: traccia `lastSentTimestamp` ed evita la chiamata di finalizzazione se `target` è già stato inviato.
99. **Rilevamento completamento video su payload annidato `user_status`**: verifica `res.data.user_status?.progress` oltre a `res.data.progress`.
100. **`resolveGameAppId()` vulnerabile a `applications[0]` nullo o senza `id`**: cerca il primo elemento valido con `typeof a.id === "string" && a.id.length > 0`.
101. **Rilevamento progresso gioco su payload annidato `user_status`**: controlla `res.data.user_status?.progress || res.data.progress`.
102. **Terminal heartbeat inviato durante rate-limit/circuit breaker**: saltato nel `finally` di `runGameQuest()` se `circuitBreakerUntil` o `globalCooldownUntil` sono attivi.
103. **Auto-Nitro `getNitroExpirationState()` limitato ad array piatti**: supporta anche `{ subscriptions: [...] }` e `{ entitlements: [...] }`.
104. **Auto-Nitro `getOrbsBalance()` ignorava saldi stringa o campo `orbs`**: converte stringhe numeriche valide e verifica `>= 0`.
105. **Auto-Nitro senza gestione CAPTCHA su `/redeem`**: notifica l'utente per il riscatto manuale nello Shop Discord in caso di `captchaRequired`.
106. **Race condition su toggle `autoNitro` all'avvio**: attende `waitForDiscordReady(gen)` prima di chiamare `checkAndRedeemAutoNitro(gen)`.
107. **Cooldown Auto-Nitro corrotto da clock di sistema avanti nel futuro**: `safeStorageGetNumber()` scarta timestamp oltre `+7 giorni`.
108. **`truncateText()` tagliava a metà coppie surrogate UTF-16 (emoji)**: usa `Array.from(str)` per tagliare su code point completi.
109. **`updateNativeUserPanel()` mostrava sempre la prima quest anche con più missioni attive**: evidenzia la missione con progresso più avanzato (o aggiornata più di recente).
110. **`updateNativeUserPanel()` fragile se l'handle non espone `.update()`**: gestisce sia oggetti `{ update }` che funzioni remover tramite `invokeRemover()`.
111. **Comando `/finish` silenzioso se `ctx.reply` non è definito**: usa `phoenix.ui.toast()` come fallback quando il picker è già aperto.
112. **`onAccountSwitch` vulnerabile a payload oggetto `{ id / userId }`**: normalizza stringa o oggetto account.
113. **Rimozione risorse fragile in `onUnload()`**: `invokeRemover()` gestisce funzioni, `.remove()` e `.dispose()`.
114. **Scan schedulati residui dopo `onUnload()`**: incrementa `pendingScanToken++` in `onUnload()` per invalidare immediatamente qualsiasi timer di scansione pendente.
115. **Copertura test end-to-end ampliata in `scripts/verify.mjs`**: verifica apertura browser via `phoenix.ui.openUrl`, assenza di `phoenix.fetch`, assenza di fasce orarie, missioni future `not_started`, unwrap di `user_status` annidato e limiti Ban Prevention ON/OFF.
