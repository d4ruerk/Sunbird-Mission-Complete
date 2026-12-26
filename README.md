# Mission Complete — Plugin Sunbird per Discord Phoenix

Plugin **v1.0.0** in JavaScript puro (QuickJS nativo, zero dipendenze esterne) per **Discord Phoenix** tramite **Sunbird**, progettato per iscrivere, completare e riscattare automaticamente le Discord Quests con camuffamento continuo dell'attività in stile umano e supporto opzionale per **Auto-Nitro tramite Orbs**.

> Progetto open-source indipendente, non affiliato a Discord, Phoenix, Sunbird o piattaforme terze.

## Compatibilità

- **Discord Phoenix Desktop** (Windows / macOS / Linux) tramite runtime **Sunbird** (esecuzione nativa del file `Mission Complete.js`, nessuna compilazione `.wasm` richiesta).
- **Discord Phoenix Mobile** (Android / iOS) con selezione automatica di `WATCH_VIDEO_ON_MOBILE`, icone Mana `res://` e selettore scorrevole `phoenix.ui.choose()`.
- **Permessi dichiarati**: `// @permissions discord http` (`discord` per le API Discord Quests/Orbs; `http` richiesto da Sunbird esclusivamente per aprire i link esterni **Donations** e **GitHub** nel browser tramite `phoenix.ui.openUrl`, senza alcuna chiamata `phoenix.fetch`).

## Funzionalità supportate (4 moduli locali)

1. **Automazione Missioni Video & Giochi** *(attiva con `Watch & Play`)* — rileva le missioni idonee su `/quests/@me`, gestisce iscrizione (`/enroll`), avanzamento video (`/video-progress` per `WATCH_VIDEO` / `WATCH_VIDEO_ON_MOBILE`), sessioni di gioco/attività (`/heartbeat` per `PLAY_ON_DESKTOP`, `PLAY_ON_DESKTOP_V2`, `PLAY_ACTIVITY`) e riscatto automatico (`/claim-reward`).
2. **Ban Prevention & Camuffamento Umano** *(attivo di default — `banPrevention: true`, operativo 24/7 senza fasce orarie)* — nessuna restrizione su orari specifici; il pulsante controlla esclusivamente l'attesa iniziale e la concorrenza:
   - **Ban Prevention ON**: attende **24 ore** dalla pubblicazione delle missioni appena uscite (eseguendo subito quelle più vecchie di 24h) e limita l'esecuzione contemporanea a **1 video + 1 gioco**.
   - **Ban Prevention OFF**: rimuove l'attesa di 24h e consente fino a **1 video + 2 giochi** contemporaneamente.
   - **Camuffamento sempre attivo (ON e OFF)**: avanzamento video rigorosamente ≤ `1.0x` in tempo reale con micro-pause casuali, heartbeat di gioco naturali (~20–25.5s con distribuzione gaussiana), ritardi umani prima di iscrizione, avvio sessione, riscatto e avvii paralleli scaglionati.
3. **Auto-Nitro tramite Orbs** *(opzionale — `autoNitro: false`)* — verifica lo stato reale di Nitro (`/billing/subscriptions` e `/entitlements`, compatibile con FakeNitro), controlla il saldo Orbs (`/virtual-currency/balance`) e riscatta automaticamente il credito Nitro da 3 giorni quando Nitro è inattivo o in scadenza entro 24 ore.
4. **Selettore Manuale & Controlli Nativi** *(comando `/finish` + pulsante header)* — permette di avviare, riprendere o riscattare manualmente qualsiasi missione supportata tramite `phoenix.ui.choose()`, con stato in tempo reale nel `UserPanel` nativo su desktop e pulsanti **Donations** / **GitHub** che aprono direttamente il link nel browser.

Nessuna telemetria esterna, nessun solver CAPTCHA automatico e nessuna richiesta HTTP `phoenix.fetch` verso server esterni.

## Caratteristiche principali

- **Interfaccia nativa Phoenix**: pulsante nell'header, pannello di avanzamento integrato (`UserPanel`), notifiche toast/banner, apertura diretta nel browser dei link di progetto e impostazioni live tramite `phoenix.settings.define()`.
- **Gestione sicura di CAPTCHA e Rate Limit**: se Discord richiede un CAPTCHA (anche su Auto-Nitro), il plugin notifica l'utente per l'azione manuale senza bloccare le altre missioni; include gestione automatica dei `429` (`retry_after`) e circuit breaker protettivo.
- **Filtro Orbs Only e supporto multi-account**: consente di limitare l'automazione alle sole missioni con ricompensa in Orbs e azzera in modo pulito lo stato su `onAccountSwitch` e `onUnload`.
- **Stabilità e manutenzione**: revisione completa documentata in [`CHANGELOG.md`](./CHANGELOG.md), con verifica automatica tramite CI GitHub Actions.

## Installazione

Repository ufficiale: [`https://github.com/d4ruerk/Sunbird-Mission-Complete`](https://github.com/d4ruerk/Sunbird-Mission-Complete)

1. Apri Discord Phoenix e vai in **Impostazioni → Sunbird → Plugins**.
2. Clicca **+ URL** e incolla il link Raw del plugin:
   ```text
   https://raw.githubusercontent.com/d4ruerk/Sunbird-Mission-Complete/main/Mission%20Complete.js
   ```
   *(In alternativa scarica `Mission Complete.js` dalla pagina Releases o dal repository e caricalo tramite **+ File**.)*
3. Configura **Ban Prevention**, **Watch & Play**, **Auto-Nitro** e **Orbs Only** direttamente dalle impostazioni del plugin.

## Verifica locale e build

```bash
node --check "Mission Complete.js"
node scripts/verify.mjs
```

Il workflow `.github/workflows/build.yml` esegue automaticamente la verifica sintattica e i test di sicurezza ad ogni push/release e include il job `build-wasm-plugin` predisposto per eventuali build Rust/`.wasm` con `sunbird-sdk`.
