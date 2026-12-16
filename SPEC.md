# SPEC — CloudSave (nom de travail)

Application de bureau Linux qui sauvegarde automatiquement un dossier local vers Google Drive, sans que l'utilisateur ait à toucher à rclone ni à systemd. Projet personnel, mais l'architecture doit permettre un partage public plus tard.

> Nom de travail : `cloudsave`. À renommer avant toute publication (éviter « Drive » ou « Google » dans le nom, pour des raisons de marque).

---

## 1. Contexte et objectif

**Problème.** Sauvegarder `/mnt/data` vers Drive avec `rclone copy` fonctionne, mais :
- la commande n'est lancée qu'une fois tous les 3 à 6 mois, donc chaque passage est énorme et se heurte aux limites de requêtes de Google (« rate limit exceeded ») ;
- les exclusions se gèrent dans un fichier texte pénible à maintenir ;
- il n'existe pas de client Google Drive officiel pour Linux, et Insync est payant.

**Objectif.** Une petite application avec :
1. une fenêtre de configuration (connexion Google, dossiers, exclusions par cases à cocher, fréquence) ;
2. une icône dans la barre système qui montre l'état et permet de lancer, mettre en pause ou ouvrir l'application ;
3. une installation transparente : l'application génère elle-même la configuration rclone et le timer systemd.

**Utilisateur cible (v1).** Une seule personne, sous LMDE avec Cinnamon, qui connaît Vue 3 mais pas Rust.

## 2. Décisions actées

| Sujet | Décision |
|---|---|
| Moteur de transfert | **rclone** (pas de réimplémentation de l'API Drive) |
| Planification | **timer systemd utilisateur** (`systemctl --user`) |
| Stack de l'application | **Tauri 2 + Vue 3 + TypeScript**, backend en Rust |
| Mode par défaut | `rclone copy` (ne supprime jamais rien sur Drive) |
| Mode miroir | `rclone sync`, en option, derrière un avertissement clair |
| Exclusions | liste d'**exclusions** (jamais d'inclusions) : un nouveau dossier est sauvegardé par défaut |
| Restauration | hors périmètre v1 (bouton « Ouvrir dans Drive » seulement) |
| Cible | LMDE / Cinnamon d'abord ; autres distributions « au mieux » |
| Langues | anglais par défaut, français en option (réglage dans l'application, pas de détection de la langue du système) |
| Public | usage personnel, **architecture compatible avec un partage futur** |

## 3. Périmètre

### Dans la v1
- Connexion à un compte Google via OAuth (navigateur), avec un client OAuth fourni par l'utilisateur.
- Un ou plusieurs **jobs** : chacun a une source locale, une destination Drive, ses exclusions, son planning, son mode.
- Arbre de dossiers à cases à cocher pour exclure des dossiers.
- Règles globales d'exclusion (`node_modules`, `.venv`, `target`, etc.), modifiables.
- Fichier marqueur `.nobackup` : tout dossier qui en contient un est exclu.
- Planification quotidienne ou hebdomadaire, avec rattrapage au réveil du portable.
- Aperçu à blanc (`--dry-run`) avant d'activer un job.
- Icône de barre système, notifications d'erreur, bouton « Sauvegarder maintenant », « Pause ».
- Journal des exécutions consultable dans l'application.
- Démarrage automatique à l'ouverture de session.
- Paquet `.deb`.

### Hors v1 (mais ne pas l'empêcher dans l'architecture)
- Restauration depuis Drive.
- Synchronisation bidirectionnelle (`bisync`).
- Autres fournisseurs que Google Drive (rclone les gère presque tous).
- Client OAuth embarqué pour les utilisateurs tiers.
- rclone embarqué dans le paquet (sidecar).
- Chiffrement côté client (`crypt`).
- AppImage / Flatpak, planificateur interne pour les systèmes sans systemd.

## 4. Architecture

### 4.1 Principe directeur
**La sauvegarde ne doit jamais dépendre de l'interface.** Le timer systemd lance un petit binaire en ligne de commande qui fait le travail. L'application Tauri ne fait que configurer et afficher l'état. On peut la fermer, elle plante, ou elle n'est pas lancée : les sauvegardes continuent.

```
┌───────────────────────┐   écrit    ┌──────────────────────────┐
│ App Tauri (UI + tray) │──────────▶ │ config.toml              │
│  - fenêtre Vue 3      │            │ unités systemd (timer)   │
│  - icône barre système│◀────────── │ status.json + logs       │
└───────────────────────┘   lit      └────────────▲─────────────┘
                                                  │ écrit
        systemd --user timer ──▶ cloudsave-cli run <job> ──▶ rclone
```

### 4.2 Structure du dépôt
Workspace Cargo avec la logique métier isolée de l'interface (c'est ce qui rendra le partage et les tests faciles) :

```
cloudsave/
├── Cargo.toml                 # workspace
├── crates/
│   ├── core/                  # bibliothèque : toute la logique, sans UI
│   │   ├── config             # lecture/écriture de config.toml, validation
│   │   ├── jobs               # modèle de job
│   │   ├── filters            # génération du fichier de filtres rclone
│   │   ├── rclone             # localisation, version, construction des commandes, exécution
│   │   ├── scheduler          # trait Scheduler + implémentation systemd
│   │   ├── status             # écriture/lecture de status.json
│   │   └── auth               # connexion Google (via rclone)
│   └── cli/                   # binaire `cloudsave-cli` : run, dry-run, status, version, schedule
├── src-tauri/                 # application Tauri (dépend de `core`)
├── src/                       # frontend Vue 3 + TS
├── tests/                     # (voir note) tests d'intégration (backend rclone « local »)
├── packaging/                 # .deb, fichier .desktop, icônes
├── SPEC.md
└── CLAUDE.md
```

> **Note (jalon 1).** Dans un workspace Cargo « virtuel », un dossier `tests/` à la racine n'est rattaché à aucun paquet et ne serait pas compilé. Les tests d'intégration vivent donc dans `crates/core/tests/` (pipeline complet) et `crates/cli/tests/` (le binaire lui-même). Le dossier `tests/` racine n'est pas créé.

### 4.3 Fichiers et emplacements (XDG)
| Rôle | Chemin |
|---|---|
| Configuration de l'application | `~/.config/cloudsave/config.toml` |
| Configuration rclone **dédiée** | `~/.config/cloudsave/rclone.conf` (permissions 0600) |
| Filtres générés (invisibles pour l'utilisateur) | `~/.local/state/cloudsave/jobs/<id>.filter` |
| État courant | `~/.local/state/cloudsave/status.json` |
| Journaux | `~/.local/state/cloudsave/logs/<id>-<date>.log` (rotation) |
| Verrous | `~/.local/state/cloudsave/<id>.lock` (un par job) et `status.lock` (protège les mises à jour de `status.json`) |
| Unités systemd | `~/.config/systemd/user/cloudsave-<id>.{service,timer}` |
| Démarrage automatique | `~/.config/autostart/cloudsave.desktop` |

L'application utilise **son propre** `rclone.conf` via `--config`, pour ne jamais modifier celui de l'utilisateur. Option : « utiliser un remote rclone existant » (le choisir dans la liste de son `rclone.conf` habituel), utile pour l'usage personnel.

### 4.4 Modèle de job (extrait de config.toml)
```toml
[[jobs]]
id = "data"                       # identifiant stable, généré
name = "Données"
source = "/mnt/data"
remote = "gdrive"                 # nom du remote rclone
destination = "MyLaptop/Data"     # chemin sur le remote
mode = "copy"                     # "copy" | "sync"
enabled = true
paused = false
profile = "normal"                # "prudent" | "normal" | "rapide"
max_delete = 100                  # mode sync seulement : --max-delete

[jobs.schedule]
frequency = "daily"               # "daily" | "weekly"
time = "12:30"
weekday = "mon"                   # si weekly
ac_power_only = true
skip_on_metered = false

[jobs.exclude]
paths = ["/Videos/brut", "/Telechargements"]   # relatifs à la source
global_patterns = ["node_modules", ".venv", "target", "__pycache__"]
marker_file = ".nobackup"
exclude_caches = true             # traduit en --exclude-if-present CACHEDIR.TAG (rclone n'a pas de flag --exclude-caches)
```
Le modèle doit permettre plusieurs jobs dès la v1, même si l'interface commence simple.

Réglages globaux (table `[settings]`, facultative) : `rclone_path` (chemin de rclone quand il n'est pas dans le `PATH`). `global_patterns` accepte des motifs glob rclone (`node_modules`, `*.tmp`) ; voir §4.7.

### 4.5 Le binaire `cloudsave-cli run <job-id>`
Appelé par systemd, ou par l'application pour « Sauvegarder maintenant ». Étapes :
1. Prendre le verrou du job (`flock`). S'il est déjà pris : sortir sans erreur (« déjà en cours »).
2. Vérifier `enabled` et `paused`.
3. **Contrôles de sécurité avant de lancer rclone** :
   - le dossier source existe, est lisible et **n'est pas vide** (cas typique : disque `/mnt/data` non monté) ; sinon, état `error` et arrêt, **surtout en mode `sync`** ;
   - rclone est présent et sa version est suffisante ;
   - le réseau est joignable (test HTTPS vers Google) ; sinon, état `offline`, sans notification d'erreur, prochaine tentative au prochain passage du timer ;
   - option `skip_on_metered` : vérifier la connexion facturée au volume (NetworkManager, propriété `Metered` lue avec `busctl`, livré avec systemd ; valeurs 1 « oui » et 3 « probablement oui » ; tout cas incertain compte comme « non facturée »). Ne s'applique qu'aux exécutions réelles (pas à `dry-run`) ; sans trace dans `status.json`, la tentative suivante est celle du timer.
4. Régénérer le fichier de filtres à partir de la config.
5. Construire la commande rclone **comme tableau d'arguments, jamais via un shell**.
6. Lancer rclone avec `--use-json-log` et des statistiques périodiques ; **lire son stderr ligne par ligne** (pas de `--log-file` : voir §4.6), le recopier dans notre journal (secrets masqués) et écrire l'avancement dans `status.json` (écriture atomique : fichier temporaire puis `rename`, sous le verrou `status.lock` car plusieurs jobs peuvent tourner en parallèle).
   Le test réseau est omis pour un remote de type `local` (utilisé par les tests ; type lu avec `rclone listremotes --long`, jamais `config show`).
7. À la fin, traduire le code de sortie et les messages en un état final et mettre à jour `status.json`. Le code seul ne suffit pas : le code 1 couvre aussi bien un fichier illisible (`warning`) qu'un remote inconnu (`error`). Lire la **dernière** ligne `stats` du log JSON et distinguer les erreurs par fichier des erreurs globales. Le log peut contenir des lignes qui ne sont pas du JSON (le message fatal final) : les ignorer sans planter (`docs/spikes.md` §3.2).

### 4.6 Commande rclone générée (référence)
```
rclone copy <source> <remote>:<destination>
  --config ~/.config/cloudsave/rclone.conf
  --filter-from ~/.local/state/cloudsave/jobs/<id>.filter
  --exclude-if-present .nobackup
  --exclude-if-present CACHEDIR.TAG
  --transfers 4 --checkers 4
  --tpslimit 8
  --drive-pacer-min-sleep 150ms
  --drive-chunk-size 32M
  --drive-stop-on-upload-limit
  --retries 5 --low-level-retries 20
  --use-json-log --stats 5s --log-level INFO
```
Il n'y a **pas** de `--log-file` : sans lui, rclone écrit son journal JSON sur stderr (stdout reste vide, vérifié au jalon 1). Le programme lit ce flux en direct, ce qui donne la progression sans relire un fichier en cours d'écriture et garde les lignes non-JSON dans l'ordre ; il écrit lui-même `logs/<id>-<date>.log`.
Profils de débit :

| Profil | transfers | checkers | tpslimit | pacer-min-sleep |
|---|---|---|---|---|
| prudent | 2 | 4 | 5 | 200ms |
| normal | 4 | 4 | 8 | 150ms |
| rapide | 8 | 8 | 10 | 100ms |

En mode `sync`, ajouter `--max-delete <N>` (valeur configurable, 100 par défaut) comme garde-fou.

> **Limite constatée au jalon 0** (`docs/spikes.md` §3.3-3.4) : `--max-delete N` ne bloque rien à l'avance. rclone supprime exactement N fichiers, puis s'arrête (code 7). C'est une **limite de dégâts**, pas une garantie « zéro suppression ». De plus, `rclone sync` d'une source existante mais vide vide la destination sans rien signaler. La vraie protection est donc le contrôle « source non vide » du CLI (§4.5, étape 3), qui est indispensable avant tout `sync`.

### 4.7 Génération du fichier de filtres
- Une règle par ligne : `- /chemin/relatif/**` pour chaque dossier exclu (ancré à la racine de la source par le `/` initial).
- Les motifs globaux (`node_modules`, `*.tmp`, etc.) s'appliquent à toute profondeur et sont des globs rclone passés tels quels. **Chaque motif produit deux règles** : `- motif` et `- motif/**`. Une règle `- node_modules` seule n'exclut pas le contenu du dossier (constaté au jalon 1). Un motif terminé par `/` (`build/`) ne vise que les dossiers.
- **Échapper** les caractères spéciaux de glob dans les noms réels de dossiers : `* ? [ ] { } \`.
- Tester avec des noms contenant espaces, accents, crochets et astérisques.
- Le fichier est un détail interne : jamais montré ni édité par l'utilisateur.

### 4.8 Planification (trait `Scheduler`)
Un trait Rust `Scheduler` avec une seule implémentation en v1 : `SystemdScheduler`. Cela permet d'ajouter plus tard un planificateur interne pour les systèmes sans systemd.

L'unité de service ne contient que l'appel au CLI ; **toute la logique reste dans le CLI** et la config, donc modifier un job ne demande pas de réécrire l'unité (seulement le timer si le planning change).

```ini
# cloudsave-<id>.service
[Unit]
Description=CloudSave — job <id>
ConditionACPower=true            # seulement si ac_power_only

[Service]
Type=oneshot
Nice=10
IOSchedulingClass=idle
TimeoutStartSec=infinity         # une sauvegarde peut durer des heures
ExecStart="/chemin/absolu/vers/cloudsave-cli" run <id>
```
```ini
# cloudsave-<id>.timer
[Timer]
OnCalendar=*-*-* 12:30:00
Persistent=true                  # rattrape un passage manqué (portable éteint)
RandomizedDelaySec=1h

[Install]
WantedBy=timers.target
```
Notes :
- Dans une session utilisateur, `After=network-online.target` n'est pas fiable : le CLI vérifie lui-même le réseau.
- Les timers utilisateur ne tournent que pendant une session ouverte. À documenter ; pas de `enable-linger` en v1.
- Opérations : écriture des fichiers, `daemon-reload`, `enable --now` / `disable --now`, et `restart` du timer quand son horaire change (un timer actif garde sinon l'ancien horaire).
- Prochaine échéance : `systemctl --user show <timer> --property=NextElapseUSecRealtime` plutôt que `list-timers` (sortie stable ; vérifié sur systemd 257). La date est en heure locale (« Thu 2026-12-17 03:00:00 CET » : le jour et l'abréviation du fuseau sont ignorés). Elle inclut le délai aléatoire du timer, donc elle est approximative.

Précisions apportées au jalon 2 (`core::scheduler`) :
- **Chemin du programme** : l'unité contient le chemin absolu de l'exécutable qui a créé le timer (`current_exe`). Un build de développement (`target/debug/...`) crée donc des timers qui pointent vers ce build. systemd **refuse** les chemins contenant `"`, `'`, `\` ou un caractère de contrôle (message « Executable path contains special characters », même échappés) : le code les refuse avec un message clair. Dans le premier mot de `ExecStart`, `%` doit être doublé (`%%`), mais `$` ne l'est **pas** : systemd ne substitue pas les variables dans le chemin de l'exécutable.
- **Unités reconnues** : chaque unité générée commence par la ligne `# Generated by cloudsave...`. Le code n'écrase, ne modifie et ne supprime **que** les fichiers qui portent cette ligne. Le dossier `~/.config/systemd/user` contient aussi les unités d'autres programmes (un timer `launchpadlib-cache-clean` y existe sur la machine d'essai) : elles ne sont jamais touchées.
- **Sémantique** : un job `enabled = false` n'a pas de timer (unités supprimées). Un job `paused = true` garde son timer ; c'est le CLI qui constate la pause à chaque passage (état `paused`). Supprimer un job de `config.toml` puis lancer `schedule apply` retire son timer. Supprimer un timer n'interrompt pas une sauvegarde en cours.
- **Commande** : `cloudsave-cli schedule apply | remove <id> | status`. Ajout par rapport à la liste du jalon 1 : l'application Tauri passera par `core::scheduler`, mais d'ici là (et pour une installation sans interface) il faut un moyen de créer les timers.
- **Environnement du service** : un service utilisateur ne reçoit pas les variables `XDG_*` du terminal. Il utilise `~/.config/cloudsave` et `~/.local/state/cloudsave`. Un `XDG_CONFIG_HOME` non standard n'est pas transmis (sans objet tant que la session de connexion ne le définit pas).
- **`RandomizedDelaySec=1h`** : le lancement réel a lieu entre l'heure choisie et une heure plus tard. Pour essayer tout de suite : `systemctl --user start cloudsave-<id>.service`.

### 4.9 Communication app ↔ CLI
Le CLI et l'application ne se parlent **pas** en direct. L'application surveille `status.json` (inotify) et les journaux. Ainsi, une sauvegarde lancée par systemd s'affiche en direct dans l'interface, et l'inverse fonctionne aussi.

Exemple de `status.json` (un objet par job) :
```json
{
  "jobs": {
    "data": {
      "state": "running",
      "started_at": "2026-12-14T12:31:02+01:00",
      "finished_at": null,
      "next_run": "2026-12-15T12:30:00+01:00",
      "progress": { "bytes": 1234567, "total_bytes": 9876543210,
                    "files": 120, "total_files": 18000,
                    "speed_bps": 2500000, "eta_s": 3600 },
      "last_result": { "state": "ok", "finished_at": "...", "transferred_files": 42, "errors": 0 },
      "last_error": null
    }
  }
}
```
États : `idle`, `running`, `ok`, `warning` (terminé avec fichiers en erreur), `error`, `paused`, `offline`, `quota_deferred` (limite journalière atteinte, reprise au prochain passage), `interrupted` (arrêté par un signal, ou processus disparu).

Précisions apportées au jalon 1 :
- `last_error` est un objet `{ "kind": "token_expired", "message": "..." }`. `kind` (`source_unavailable`, `rclone_unavailable`, `remote_config`, `token_expired`, `max_delete`, `rclone`, `internal`) est stable et sert à traduire le message dans l'interface.
- `next_run` n'est **jamais** écrit par le CLI (il ne le connaît pas) : l'application le complète à partir de `systemctl list-timers` (jalon 2/3).
- Un job affiché `running` dont le verrou n'est plus tenu (processus tué, coupure de courant) est lu comme `interrupted` (`StatusStore::read_effective`).
- Plusieurs processus réécrivent le même fichier : chaque mise à jour se fait sous `status.lock`.

### 4.10 Connexion Google
- Utiliser le flux OAuth de rclone (navigateur + redirection locale). Claude Code doit **vérifier dans la documentation rclone** la meilleure façon de le piloter sans terminal (par exemple `rclone authorize` suivi de `rclone config create ... token=...`).
- **Client OAuth** : l'utilisateur fournit son `client_id` et son `client_secret`. L'application l'accompagne avec un petit guide pas à pas (création du projet Google Cloud, écran de consentement, **passage en « production »** : en mode « test », le jeton de rafraîchissement expire au bout de 7 jours).
- Derrière une interface `OAuthClientProvider`, pour pouvoir plus tard livrer un client embarqué.
- Scope par défaut : `drive`. À évaluer pour la version partagée : `drive.file` (l'application ne voit que ce qu'elle crée), qui évite la vérification Google lourde. À valider que la détection des différences reste correcte avec ce scope.
- Pour passer le client en « production », Google exige (page *Branding*) un nom, un e-mail de support, une **URL de page d'accueil** et une **URL de politique de confidentialité**, toutes deux sur un **domaine dont la personne est propriétaire vérifié** dans Google Search Console (`github.com` est refusé). Le guide doit le prévoir ; pour ce projet, les pages sont dans `site/` et servies par GitHub Pages sur un sous-domaine du domaine personnel du mainteneur. Le scope `drive` étant « restreint », un projet publié reste **non vérifié** (avertissement à la connexion, 100 utilisateurs maximum) : suffisant pour l'usage personnel de la v1 ; la vérification Google (vidéo, audit de sécurité) est hors v1. Sans publication, l'erreur `403 access_denied` apparaît si le compte n'est pas déclaré testeur.
- Détecter un jeton expiré ou révoqué (`invalid_grant`) et proposer « Se reconnecter » sans perdre le reste de la configuration.
- Le jeton et le secret ne vivent que dans `rclone.conf` (0600). Ne jamais les écrire dans les journaux ni les afficher.
- **Mise en œuvre (jalon 1, `core::auth`)** : `rclone authorize drive --auth-no-open-browser` reçoit `client_id` et `client_secret` par les variables d'environnement `RCLONE_DRIVE_CLIENT_ID` / `RCLONE_DRIVE_CLIENT_SECRET` (vérifié : rclone utilise bien ce client), donc **jamais en argument** (visible dans `ps`). Le remote est écrit directement dans notre `rclone.conf` (0600, autres sections conservées) plutôt que par `rclone config create`, qui exigerait le secret en argument. Délai maximum de 5 minutes et annulation possibles. `check_connection` utilise `rclone about`.

### 4.11 Localisation de rclone
Interface `RcloneLocator` : chercher dans le `PATH`, puis dans un chemin configuré, puis (plus tard) dans un binaire embarqué. Vérifier la version (la version des dépôts Debian est souvent ancienne). **Version minimale retenue : 1.60.1**, celle que fournissent LMDE 6 et 7 (décision actée après le jalon 0 ; tous les flags utilisés y existent, `docs/spikes.md` §4) et afficher un message clair avec la marche à suivre si elle est trop vieille.

## 5. Interface

### 5.1 Barre système (Tauri 2)
- Icônes d'état : OK, en cours, avertissement, erreur, pause.
- Menu : ligne d'état (« Dernière sauvegarde : il y a 3 h »), **Sauvegarder maintenant**, **Pause / Reprendre**, **Ouvrir CloudSave**, **Voir le journal**, **Quitter**.
- Fermer la fenêtre la **masque** (l'application reste dans la barre). Instance unique.
- Vérifié au jalon 0 : l'icône, l'info-bulle, le menu et le masquage de fenêtre fonctionnent sous Cinnamon (StatusNotifier), sans repli nécessaire. Limites : pas d'événement de clic sur l'icône elle-même sous Linux (tout passe par le menu), et la largeur du menu ne s'adapte pas, donc la ligne d'état doit rester **courte** (`docs/spikes.md` §1).
- Notifications de bureau : erreurs, limite journalière atteinte, jeton expiré, première sauvegarde réussie. **Pas de notification à chaque succès.**

### 5.2 Fenêtre principale
1. **Assistant de démarrage** (première ouverture) : rclone détecté → connexion Google → source et destination → exclusions → fréquence → résumé avec **aperçu à blanc** → activer.
2. **Tableau de bord** : liste des jobs, état, dernière et prochaine exécution, barre de progression, bouton « Sauvegarder maintenant ».
3. **Édition d'un job** :
   - source (sélecteur de dossier) ;
   - destination (navigateur de dossiers Drive, chargement à la demande via `rclone lsjson`) ;
   - **arbre d'exclusions** : cases à cocher, chargement à la demande, état partiel pour les dossiers dont seule une partie est exclue, taille estimée calculée en arrière-plan ;
   - règles globales et marqueur `.nobackup` ;
   - mode `copy` / `sync` (le passage à `sync` demande une confirmation explicite) ;
   - profil de débit, planning, conditions (secteur, connexion facturée).
4. **Journal** : liste des exécutions, détail, fichiers en erreur, bouton « copier le rapport ».
5. **Réglages** : compte Google (reconnexion), chemin de rclone, démarrage automatique, notifications, langue.

### 5.3 Principes d'interface
- Aucun jargon rclone ou systemd dans l'interface principale. Un panneau « Avancé » peut montrer la commande générée en lecture seule.
- Les chaînes de caractères passent toutes par `vue-i18n` (en par défaut, fr en option).
- Cible : clair et sobre, intégré à Cinnamon (thème clair/sombre suivi si possible).

## 6. Cas d'erreur à gérer

| Situation | Comportement attendu |
|---|---|
| rclone absent ou version trop ancienne | Message clair et marche à suivre ; aucun job ne démarre |
| Jeton expiré / révoqué | État `error`, notification, bouton « Se reconnecter » |
| Dossier source absent, vide ou non monté | Arrêt avant rclone ; en mode `sync`, **jamais** de suppression |
| Pas de réseau | État `offline`, pas d'alarme ; nouvelle tentative au prochain passage |
| `rateLimitExceeded` (403/429) | Laisser le pacer et les retries de rclone agir ; ne pas alerter si l'exécution aboutit |
| Limite d'envoi journalière (750 Go) atteinte | État `quota_deferred`, reprise automatique au prochain passage |
| Fichiers illisibles (permissions) | État `warning`, liste dans le journal, le reste est sauvegardé |
| Liens symboliques | Ignorés (comportement par défaut de rclone), signalés dans le journal |
| Deux exécutions en parallèle | Le verrou empêche la seconde, sans erreur |
| Mise en veille pendant une exécution | rclone reprend avec ses retries ; sinon repris au passage suivant |
| systemd indisponible | Message d'erreur explicite (v1 : non supporté) |
| Suppression massive en mode `sync` | Limitée à N suppressions par `--max-delete`, puis arrêt (code 7) ; état `error` expliqué |

## 7. Sécurité et robustesse
- Aucune commande construite par concaténation de chaînes dans un shell : toujours un tableau d'arguments.
- `rclone.conf` en 0600 ; secrets masqués dans l'interface et les journaux.
- Écritures de fichiers d'état atomiques.
- Rotation des journaux (par exemple 30 jours ou 20 Mo par job).
- L'application ne supprime jamais de données utilisateur, locales ou distantes, hors du mode `sync` explicitement choisi.

## 8. Tests et critères d'acceptation

### 8.1 Stratégie de test
- **Tests unitaires** (`core`) : génération et échappement des filtres, génération des unités systemd, traduction des codes de sortie, analyse du JSON de rclone, lecture/écriture de la config.
- **Tests d'intégration** : utiliser le backend `local` de rclone comme « faux Drive » (un dossier temporaire joue le rôle de destination). Cela teste tout le pipeline (filtres, exclusions, `.nobackup`, mode `copy` vs `sync`, garde-fous) sans compte Google.
- **Test manuel guidé** : connexion Google réelle, première grosse sauvegarde, tray sous Cinnamon.

### 8.2 Critères d'acceptation (v1)
1. Depuis une machine propre avec rclone installé, un utilisateur configure un job via l'assistant en moins de 5 minutes, sans ouvrir un terminal.
2. Après fermeture complète de l'application, le timer systemd lance quand même la sauvegarde à l'heure prévue.
3. Un dossier coché « exclu » (y compris avec des espaces, accents ou crochets dans son nom) n'est jamais envoyé ; un dossier contenant `.nobackup` non plus.
4. Un nouveau dossier créé après la configuration est sauvegardé par défaut.
5. Si la source n'est pas montée, rien n'est supprimé sur Drive, quel que soit le mode, et l'utilisateur est averti.
6. Une limite de requêtes ou d'envoi n'entraîne pas d'échec : l'exécution aboutit ou est reportée proprement.
7. Fermer la fenêtre laisse l'icône dans la barre ; « Sauvegarder maintenant » et « Pause » fonctionnent ; l'icône reflète l'état réel.
8. Le jeton Google n'apparaît dans aucun journal ni écran.
9. Le paquet `.deb` s'installe sur LMDE et l'application démarre à l'ouverture de session.

## 9. Jalons proposés

0. **Sondes** (terminé, voir `docs/spikes.md`) (courtes, jetables) : icône de barre système Tauri sous Cinnamon ; pilotage du flux OAuth de rclone sans terminal ; lecture du JSON de statistiques de rclone ; version de rclone dans les dépôts LMDE. Consigner les résultats dans `docs/spikes.md`.
1. **Cœur + CLI** (terminé, voir « Jalon 1 » dans `docs/ARCHITECTURE.md` et `docs/spikes.md`) : config, filtres, construction de commande, `cloudsave-cli run` / `dry-run` / `status`, tests avec le backend `local`, et `core::auth`. Reste à valider avec un vrai compte : voir la liste « Non vérifié » de `docs/spikes.md`.
2. **Planification** (terminé, voir `docs/ARCHITECTURE.md` et `docs/spikes.md` § « Jalon 2 ») : `SystemdScheduler`, génération et activation des unités, lecture de la prochaine échéance, `skip_on_metered`, commande `cloudsave-cli schedule`.
3. **Coquille Tauri** (terminé, voir `docs/ARCHITECTURE.md` § « The desktop app » et `docs/spikes.md` § « Jalon 3 ») : fenêtre minimale, icône de barre système, lecture de `status.json`, instance unique, démarrage automatique.
4. **Interface complète** (terminé, voir `docs/ARCHITECTURE.md` § « The desktop app » et `docs/spikes.md` § « Jalon 4 ») : assistant, tableau de bord, arbre d'exclusions, navigateur Drive, journal, réglages, i18n. Reste à valider avec un vrai compte : navigation dans Drive et connexion Google complète.
5. **Finitions** : notifications, gestion fine des erreurs, `.deb`, README, mode d'emploi du client OAuth.
   - **Contrôle du secteur dans le CLI** (décidé après le jalon 2, `docs/spikes.md` § « Jalon 2 », piste 1) : aujourd'hui `ac_power_only` devient `ConditionACPower=true` dans l'unité, et systemd saute le service **en silence** sur batterie (le CLI n'est pas lancé, `status.json` ne change pas, le passage est perdu). À faire : retirer la condition de l'unité, vérifier le secteur dans `cloudsave-cli run` (à côté du réseau et de la connexion facturée, §4.5 étape 3) et écrire un état visible « ignoré : sur batterie » (nouvel état ou `NotRunReason`, à nommer), traduit dans l'interface. Un rattrapage au branchement du chargeur reste à étudier à part.

Chaque jalon se termine par une démonstration reproductible et des tests qui passent.

## 10. Points à vérifier par Claude Code (ne pas supposer)
- Meilleure méthode pour piloter l'OAuth de rclone depuis une application.
- Format exact des statistiques en `--use-json-log` et des messages d'erreur Drive (quota, limite d'envoi), pour la traduction des états.
- Codes de sortie de rclone pertinents.
- Comportement de la détection de différences avec le scope `drive.file`.
- Rendu de l'icône de barre système sous Cinnamon.
- Disponibilité de `--drive-stop-on-upload-limit`, `--max-delete`, `--exclude-if-present` dans la version minimale de rclone retenue.

## 11. Évolutions possibles (hors v1)
Restauration, `bisync`, autres fournisseurs, rclone embarqué, client OAuth embarqué, AppImage/Flatpak, planificateur interne, chiffrement côté client, statistiques d'historique.
