# CLAUDE.md — CloudSave

Application de bureau Linux (Tauri 2 + Vue 3 + TypeScript, backend Rust) qui sauvegarde un dossier local vers Google Drive en pilotant **rclone** et un **timer systemd utilisateur**. Lire `SPEC.md` en entier avant de commencer : c'est la source de vérité.

## Contexte sur la personne qui maintient le projet
- Développeur full-stack à l'aise avec **Vue 3**, TypeScript, Java et Python. **Ne connaît pas Rust.**
- Conséquence : le code Rust doit rester **simple et lisible** (pas de macros ou de génériques inutilement subtils, peu de `unsafe`, jamais de `unwrap()` hors tests). Préférer la clarté à la concision. Commenter le *pourquoi* des choix non évidents.
- Maintenir `docs/ARCHITECTURE.md` avec un court glossaire des notions Rust utilisées (ownership, `Result`, traits…), en mots simples, mis à jour au fil des jalons.

## Principes non négociables
1. **La sauvegarde ne dépend jamais de l'interface.** Toute la logique métier est dans `crates/core`, appelée par `crates/cli` (lancé par systemd) et par l'application Tauri. Aucune logique de sauvegarde dans `src-tauri` ni dans le frontend.
2. **Jamais de shell.** Les commandes sont construites comme tableaux d'arguments (`std::process::Command::arg`). Aucune concaténation de chaînes dans une commande.
3. **Ne jamais supprimer de données utilisateur**, locales ou distantes, hors du mode `sync` explicitement choisi et protégé par ses garde-fous (source non vide, `--max-delete`).
4. **Secrets** : le jeton OAuth et le `client_secret` ne vont que dans `rclone.conf` (0600). Jamais dans les journaux, les messages d'erreur ou l'interface.
5. **rclone dédié** : utiliser `--config ~/.config/cloudsave/rclone.conf`. Ne pas toucher au `rclone.conf` habituel de l'utilisateur.
6. **Écritures atomiques** pour `status.json` et la config (fichier temporaire + `rename`).
7. **Exclusions** : on exclut, on n'inclut jamais. Un nouveau dossier est sauvegardé par défaut.

## Disposition du dépôt
```
crates/core/   bibliothèque : config, jobs, filters, rclone, scheduler, status, auth
crates/cli/    binaire cloudsave-cli (run, dry-run, status, version)
src-tauri/     application Tauri (dépend de core)
src/           frontend Vue 3 + TS
tests/         tests d'intégration (backend rclone « local »)
packaging/     .deb, .desktop, icônes
docs/          ARCHITECTURE.md, spikes.md
```

## Commandes (à compléter au fil du projet)
```bash
npm install && npm run build      # once, and after any frontend change: src-tauri embeds dist/
npm test                          # frontend unit tests (node:test, no extra dependency)
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
npm run dev                       # frontend seul (dans un navigateur, sans Rust)
npm run tauri dev                 # application complète
npm run tauri build               # paquet .deb
```
Avant de déclarer un jalon terminé : `cargo fmt`, `cargo clippy` sans avertissement, `cargo test` vert, `npm run build` sans erreur.

## Conventions
- **Code, identifiants, commentaires, messages de commit : en anglais.** **Textes de l'interface : via `vue-i18n`**, anglais par défaut (`en`) et français en option (`fr`), choisi dans les réglages (pas de détection de la langue du système). Aucune chaîne visible en dur dans les composants.
- Frontend : Vue 3 Composition API, `<script setup lang="ts">`, TypeScript strict, Pinia pour l'état global si nécessaire. Pas de bibliothèque d'interface lourde : garder le bundle léger (l'application reste résidente).
- Rust : édition 2021 ou plus récente, `thiserror` pour les erreurs de bibliothèque, `anyhow` seulement dans les binaires, `serde` pour la config et l'état, `tracing` pour les journaux.
- **Demander avant d'ajouter une dépendance** (Rust ou npm) et justifier son besoin en une phrase. Préférer la bibliothèque standard quand c'est raisonnable.
- Commits petits et ciblés ; un jalon = une suite de commits qui compilent et passent les tests.

## Tests
- Tout code de `core` a des tests unitaires : génération et échappement des filtres (espaces, accents, `[ ] * ? { } \`), unités systemd, traduction des états, analyse des statistiques rclone, config.
- Les tests d'intégration utilisent le backend **`local`** de rclone comme faux Drive (dossier temporaire). **Ne jamais exiger un vrai compte Google dans les tests automatiques.**
- Les cas d'erreur de la section 6 de `SPEC.md` doivent chacun avoir un test ou, à défaut, une justification écrite.

## Méthode de travail
- Suivre les **jalons** de `SPEC.md` section 9, dans l'ordre. Commencer par le **jalon 0 (sondes)** et consigner les résultats dans `docs/spikes.md` avant d'écrire l'architecture définitive.
- La section 10 de `SPEC.md` liste ce qu'il faut **vérifier dans la documentation actuelle de rclone et de Tauri** plutôt que supposer. Ne pas inventer de flags ou de formats : les tester.
- Si un choix du `SPEC.md` se révèle irréaliste (par exemple l'icône de barre système sous Cinnamon), **ne pas contourner en silence** : documenter dans `docs/spikes.md`, proposer une alternative, et demander.
- À la fin de chaque jalon : résumer ce qui marche, ce qui reste, et ce que la personne peut tester elle-même (commandes exactes).

## Penser au partage futur (sans sur-construire)
Le projet est personnel pour l'instant, mais garder ces coutures propres :
- `Scheduler` (trait), `RcloneLocator`, `OAuthClientProvider` : une seule implémentation en v1, mais derrière une interface.
- Modèle de job indépendant de Google Drive (un « remote » rclone générique) même si l'interface ne propose que Drive.
- Chemins via les conventions XDG, jamais codés en dur pour une machine.
- Pas de chemin, nom d'utilisateur ou identifiant personnel dans le dépôt.
- Nom de travail `cloudsave` : prévoir qu'il puisse être renommé facilement (constante unique pour le nom, ne pas le répéter en dur).
