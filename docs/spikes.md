# Jalon 0 — Sondes (spikes)

Résultats des sondes demandées par `SPEC.md` §9 (jalon 0) et §10. Le code de sonde est jetable (`spikes/`) ; seul ce document est un livrable.

**Légende :** ✅ confirmé · ⚠️ partiel ou avec réserve · ❌ contredit le SPEC · ⏳ pas encore fait

## Environnement des essais

| Élément | Valeur |
|---|---|
| OS | LMDE 7 (« gigi », base Debian 13 trixie), noyau 6.12 |
| Bureau | Cinnamon, session **X11** |
| rclone installé | `v1.60.1-DEV` (paquet Debian `1.60.1+dfsg-4`), go1.23.2 |
| rclone le plus récent | `1.76.1` (publié le 2026-12-09, d'après `rclone selfupdate --check`) |
| node / npm | v22 |
| Rust (cargo, rustc) | **non installé** au début du jalon 0 |

Tous les essais « local » utilisent le backend `local` de rclone (dossiers temporaires), sans compte Google. Aucun secret réel n'apparaît ici : les valeurs de jeton sont fictives.

## Synthèse

| # | Sonde | Verdict | À retenir |
|---|---|---|---|
| 3 | Statistiques JSON et codes de sortie | ✅ (local) / ⚠️ (erreurs Drive non reproduites) | Objet `stats` structuré ; le code 1 ne suffit pas à distinguer `warning` et `error` ; `--max-delete` n'est **pas** un blocage préalable |
| 3b | Échappement du fichier de filtres | ✅ | Sans échappement, `a[1]`, `br{a,b}`, `back\slash`, `[x]` **fuient** ; avec échappement, tout est exclu |
| 4 | Version de rclone et flags | ❌ pour `--exclude-caches` | Flag inexistant en 1.60.1 ; LMDE 6 et 7 fournissent toutes deux la 1.60.1 |
| 2 | OAuth sans terminal | ✅ | `rclone authorize drive <id> <secret>` renvoie un jeton JSON sur stdout ; création du `rclone.conf` en 0600 validée |
| 1 | Icône de barre système sous Cinnamon | ✅ | Icône, menu, info-bulle et masquage de fenêtre fonctionnent ; ligne d'état du menu à garder courte ; pas de clic sur l'icône |
| 5 | Scope `drive.file` (facultatif) | ⏸️ reportée | Non bloquante : le SPEC la range dans le partage futur. Un client OAuth existe désormais pour la faire plus tard |

## Décisions à trancher (résumé)

1. **`--exclude-caches` n'existe pas.** Le SPEC §4.6 et §4.4 (`exclude_caches`) doivent changer : utiliser `--exclude-if-present CACHEDIR.TAG` (testé, fonctionne). Le flag peut être répété.
2. **`--max-delete N` supprime N fichiers puis s'arrête** (code 7). Le SPEC §6 (« Bloquée par `--max-delete` ») est inexact : le garde-fou limite les dégâts, il ne les empêche pas. Voir §3.4 pour les options.
3. **Version minimale de rclone : 1.60.1 (décision actée).** C'est la version fournie par LMDE 6 et 7. Elle a tout ce dont le SPEC a besoin une fois `--exclude-caches` remplacé. Voir §4.
4. **`rclone config show` affiche les secrets en clair.** L'application ne devra jamais l'appeler ni journaliser sa sortie.
5. **✅ Publication du client OAuth : faite le 2026-12-14** (statut « In production », type Externe, plafond de 100 utilisateurs). Enseignements pour le guide du jalon 5 :
   - le bouton « Publish app » exige, page *Branding*, nom, e-mail de support, **URL de page d'accueil** et **URL de politique de confidentialité**, sur un **domaine vérifié dans Search Console** (`github.com` est refusé) ;
   - le scope `drive` est « restreint » : Google affiche ensuite la bannière « Your app requires verification » et la page *Data access* réclame justification, usage des données et **vidéo YouTube**. Ce dossier de **vérification** n'est **pas nécessaire pour publier** ni pour un usage personnel : l'application reste « non vérifiée » (avertissement à la connexion, 100 utilisateurs maximum). Ignorer la bannière ;
   - la vérification complète (vidéo + audit de sécurité annuel pour un scope restreint) est hors v1. Pour un partage public futur, étudier `drive.file` (scope non sensible, sans vérification lourde) : sonde 5, reportée ;
   - solution retenue pour les pages : `site/`, publié par GitHub Pages sur un sous-domaine du domaine du mainteneur (DNS chez Cloudflare, enregistrement `CNAME` en « DNS only »).

---

## 3. Sonde 3 — Statistiques JSON, codes de sortie, filtres

### 3.1 Format des statistiques (`--use-json-log --stats 1s --log-level INFO`)

Commande :

```bash
rclone copy SRC DST --use-json-log --stats 1s --log-level INFO --log-file stats.log
```

Chaque période produit une ligne JSON dont le champ `msg` est le texte humain et dont le champ **`stats`** est un objet structuré. C'est ce dernier qu'il faut lire, jamais `msg`.

```json
{
  "bytes": 9000002, "totalBytes": 9000002,
  "transfers": 4,   "totalTransfers": 4,
  "checks": 0,      "totalChecks": 0,
  "deletes": 0, "deletedDirs": 0, "renames": 0,
  "speed": 2126887.9, "eta": 0, "elapsedTime": 4.29,
  "errors": 0, "fatalError": false, "retryError": false,
  "transferring": [ { "name": "f1.bin", "bytes": 749568, "size": 3000000,
                      "percentage": 24, "speed": 750150.7, "eta": null } ]
}
```

- Le champ `lastError` n'apparaît **que** quand il y a des erreurs.
- `eta` vaut `null` tant qu'il n'est pas calculable.
- `totalBytes` et `totalTransfers` grandissent pendant le listage : le total n'est pas connu au départ.
- Correspondance avec `status.json` (SPEC §4.9) : `bytes`, `totalBytes`, `speed` (→ `speed_bps`), `eta` (→ `eta_s`), `transfers` / `totalTransfers` (→ `files` / `total_files`).
- Les lignes de journal individuelles portent `level`, `msg`, `object` (nom du fichier) et `time`. Exemple : `{"level":"info","msg":"Copied (new)","object":"sub/small.txt",...}`.

**⚠️ Le log JSON contient des lignes qui ne sont pas du JSON.** Le message fatal final (`Failed to copy: ...`) est écrit en texte brut dans le fichier de log, même avec `--use-json-log`. Le parseur de `core/rclone` doit **ignorer sans planter** toute ligne non JSON, et la conserver comme texte pour le journal.

### 3.2 Codes de sortie observés (backend `local`)

| Situation | Code | Message (stderr) |
|---|---|---|
| Copie réussie | 0 | — |
| Rien à copier (déjà à jour) | 0 | — |
| Rien à copier + `--error-on-no-transfer` | 9 | — |
| Source inexistante (`copy` ou `sync`) | 3 | `directory not found` |
| Fichier source illisible (`chmod 000`) | **1** | `failed to open source object: ... permission denied` |
| Lien symbolique dans la source | 0 | `NOTICE: link: Can't follow symlink without -L/--copy-links` |
| Remote inconnu | **1** | `didn't find section in config file` |
| Flag inconnu | **1** | `Fatal error: unknown flag` |
| `sync` avec `--max-delete` dépassé | 7 | `--max-delete threshold reached` |
| SIGTERM / SIGINT | 143 / 130 | (tué par le signal, code shell 128+n) |

Table officielle des codes (doc rclone) : 0 succès, 1 non catégorisée, 2 syntaxe, 3 dossier introuvable, 4 fichier introuvable, 5 temporaire, 6 moins grave, 7 fatale, 8 `--max-transfer`, 9 aucun transfert (avec `--error-on-no-transfer`), 10 `--max-duration`.

**Conséquence pour `core/status` :** le code de sortie **seul ne suffit pas**.
- Un fichier illisible (à classer `warning`) et un remote inconnu (à classer `error`) donnent tous deux le code 1.
- Règle proposée : lire la **dernière** ligne `stats` du log.
  - code 0 et `errors == 0` → `ok` ;
  - code 1 et `errors > 0` avec des lignes d'erreur portant un champ `object` (erreurs par fichier) → `warning` ;
  - code 1 sans `stats` ou sans `object` → `error` ;
  - code 3 → `error` (source ou destination absente) ;
  - code 7 → `error` ; le message distingue `--max-delete` d'un compte suspendu ou d'une limite d'envoi ;
  - code 130 ou 143 → `interrupted` (le CLI ne doit pas laisser `running` dans `status.json`).

**⚠️ Non reproduit en local :** les erreurs propres à Drive (`rateLimitExceeded`, limite d'envoi de 750 Go). La doc rclone dit que `--drive-stop-on-upload-limit` rend l'erreur « fatale » en s'appuyant sur des chaînes de message que Google ne documente pas, et la page ne cite ni `uploadLimitExceeded` ni le code de sortie. **Justification écrite (CLAUDE.md, « Tests ») :** ces cas ne sont vérifiables qu'avec un vrai compte. Le test unitaire de `core/status` utilisera des lignes de log **fabriquées** d'après la doc, et la vérification réelle est reportée au test manuel guidé (SPEC §8.1).

### 3.3 `sync` : la source vide vide la destination

```text
rclone sync <dossier existant mais vide> <destination avec 5 fichiers>   → exit 0, destination vidée
```

Aucune protection native. Le contrôle « source non vide » du CLI (SPEC §4.5 étape 3) est donc **indispensable** et ne peut pas être délégué à rclone. Il doit s'appliquer avant tout `sync`, et même avant un `copy`, pour rester cohérent.

### 3.4 `--max-delete` n'est pas un blocage préalable

Essai : 20 fichiers en destination, source vide, `sync --max-delete N`.

| N | Code | Fichiers restants |
|---|---|---|
| 1 | 7 | 19 |
| 2 | 7 | 18 |
| 3 | 7 | 17 |

rclone supprime **exactement N fichiers**, puis s'arrête avec `Got fatal error on delete: --max-delete threshold reached`. En `--dry-run`, rien n'est supprimé et les mêmes messages apparaissent.

Options pour tenir la promesse du SPEC (à trancher au jalon 1) :
- **A.** Garder `--max-delete` comme limite de dégâts (N supprimés au pire) et corriger le SPEC. Simple, mais pas de garantie « zéro suppression ».
- **B.** Lancer d'abord un `sync --dry-run` et compter les lignes `Skipped delete`. Garantie réelle, mais coûte un listage complet de plus sur Drive (le problème de limites que le projet veut éviter).
- **C.** Combiner `--max-delete` bas par défaut et `--backup-dir` (les fichiers « supprimés » vont dans un dossier de rattrapage sur le remote). À étudier : cela contredit « ne jamais supprimer » par accumulation de données.

Recommandation : **A** pour la v1, avec le contrôle de source non vide (§3.3), et un avertissement explicite dans l'interface au passage en mode `sync`.

### 3.5 Échappement dans le fichier de filtres

Dossiers de test : `my dir`, `été à Noël`, `a[1]`, `star*`, `q?`, `br{a,b}`, `back\slash`, `[x]`, `plain`, `node_modules`, chacun à la racine et sous `sub/`. Règles ancrées de la forme `- /<nom>/**`.

| Règles | Résultat |
|---|---|
| **Non échappées** | exclus : `my dir`, `été à Noël`, `star*`, `q?` · **non exclus (fuite)** : `a[1]`, `br{a,b}`, `back\slash`, `[x]` |
| **Échappées** (`\[ \] \* \? \{ \} \\`) | **les 8 dossiers sont exclus** ; les homonymes sous `sub/` sont conservés (l'ancrage `/` fonctionne) |
| `- node_modules/**` (non ancré) | exclu à toute profondeur |
| `--exclude-if-present .nobackup` | le dossier contenant le marqueur est exclu en entier |

Notes :
- `star*` et `q?` semblent exclus sans échappement, mais c'est parce que `*` et `?` jouent le rôle de jokers : ils exclueraient aussi `starfish` ou `qa`. C'est un sur-filtrage silencieux, aussi grave qu'une fuite.
- Règle d'échappement confirmée par la doc : un `\` devant `* ** ? \ [ { }` rend le caractère littéral. Espaces et accents n'ont pas besoin d'échappement.
- Les tests unitaires de `core/filters` devront couvrir ces dix noms (SPEC §4.7, CLAUDE.md « Tests »).

---

## 4. Sonde 4 — Version de rclone et flags

### 4.1 Versions disponibles

| Source | Version |
|---|---|
| Debian 12 bookworm (base de LMDE 6) | `1.60.1+dfsg-2+b5` |
| Debian 13 trixie (base de LMDE 7, la machine d'essai) | `1.60.1+dfsg-4` |
| Debian sid / forky | `1.75.2-2` |
| Backports bookworm / trixie | aucun paquet rclone |
| Dernière version amont | `1.76.1` (2026-12-09) |

La version des dépôts (1.60.1) est donc **la même sur LMDE 6 et 7** et a plus de 3 ans de retard sur l'amont. La doc d'installation de rclone déconseille les paquets de distribution et recommande le script officiel (`curl https://rclone.org/install.sh | sudo bash`) ou le binaire précompilé ; elle ne dit pas si `rclone selfupdate` fonctionne sur un paquet de distribution. Sur la machine d'essai, `rclone selfupdate --check` répond (« yours: 1.60.1-DEV, latest: 1.76.1 »).

### 4.2 Flags du SPEC testés dans la 1.60.1

| Flag | Présent | Remarque |
|---|---|---|
| `--filter-from` | ✅ | |
| `--exclude-if-present` | ✅ | testé : exclut le dossier ; répétable |
| `--max-delete` | ✅ | voir §3.4 |
| `--drive-stop-on-upload-limit` | ✅ | non testable en local |
| `--drive-pacer-min-sleep` | ✅ | défaut 100 ms (le SPEC met 150 ms) |
| `--drive-chunk-size` | ✅ | défaut 8 Mi (le SPEC met 32M) |
| `--tpslimit` | ✅ | |
| `--use-json-log`, `--stats`, `--log-file`, `--log-level` | ✅ | objet `stats` présent (§3.1) |
| `--error-on-no-transfer` | ✅ | |
| **`--exclude-caches`** | ❌ | `Fatal error: unknown flag`. Introuvable aussi dans la doc de filtrage actuelle. Probablement une confusion avec `restic`. |
| `--max-delete-size` | ❌ | n'existe pas |

**Remplacement de `--exclude-caches` :** `--exclude-if-present CACHEDIR.TAG`, testé avec un fichier `CACHEDIR.TAG` : le dossier est exclu. Conséquence sur le modèle de job : `exclude_caches = true` se traduit en un deuxième `--exclude-if-present CACHEDIR.TAG`.

**Réserve de vérification :** les versions d'introduction des flags n'ont pas pu être confirmées dans le changelog (lecture partielle) ; ce n'est pas bloquant, puisque tout ce qui est utilisé existe dans la 1.60.1 testée. Je n'ai **pas** testé les flags sur la 1.76.1 (pas téléchargée).

### 4.3 Recommandation

- **Version minimale : 1.60.1** (ce que fournit LMDE), à condition de retirer `--exclude-caches`. Le CLI vérifie `rclone version` au démarrage et affiche la marche à suivre sinon (SPEC §4.11).
- Si l'on exige plus récent, il faut expliquer une installation hors dépôts à l'utilisateur ; ça alourdit le critère « moins de 5 minutes » (SPEC §8.2).
- **Rappel important :** la doc rclone indique que le `client_id` partagé par défaut « sera retiré en 2026 », donc le client OAuth personnel est obligatoire, ce qui confirme le SPEC §4.10.

---

## 2. Sonde 2 — Piloter l'OAuth de rclone sans terminal

**Statut : ✅ confirmé avec un vrai client OAuth et un vrai compte. L'appel réel à Drive avec ce jeton n'a pas été fait (reporté au test manuel du jalon 1).**

### 2.1 Ce qui est confirmé (rclone 1.60.1)

1. **`rclone authorize`** accepte le client OAuth en arguments, sans passer par `rclone config` :
   ```bash
   rclone authorize drive <client_id> <client_secret> --auth-no-open-browser
   ```
   Il écoute sur `http://127.0.0.1:53682/` et affiche sur **stderr** :
   ```text
   NOTICE: Make sure your Redirect URL is set to "http://127.0.0.1:53682/" in your custom config.
   NOTICE: Please go to the following link: http://127.0.0.1:53682/auth?state=...
   NOTICE: Waiting for code...
   ```
   Sans `--auth-no-open-browser`, il ouvre le navigateur lui-même. L'application peut donc soit laisser rclone ouvrir le navigateur, soit lire l'URL sur stderr et l'ouvrir elle-même (via le navigateur par défaut).
2. **Création du remote sans interaction** avec un jeton déjà obtenu :
   ```bash
   rclone config create --config <rclone.conf dédié> NOM drive \
       client_id=<id> client_secret=<secret> scope=drive \
       token='<JSON du jeton>' config_is_local=false --non-interactive
   ```
   - le fichier `rclone.conf` est créé en **0600** même avec un `umask` de 022 ;
   - le remote est écrit dans le fichier ;
   - la commande affiche tout de même un JSON de question (`"State": "*oauth-confirm,..."`, « Already have a token - refresh? »). Le code doit **ignorer** cette sortie et vérifier ensuite le résultat (par exemple avec `rclone lsjson`).
3. Le `rclone.conf` habituel de l'utilisateur n'a pas été modifié (vérifié par la date de modification, sans lire le contenu).

### 2.2 Points d'attention

- **`rclone config show` affiche `client_secret` et `token` en clair.** Ne jamais l'appeler dans l'application, ni journaliser sa sortie.
- **Passer le secret en argument de ligne de commande** le rend visible dans `ps` pour les autres processus de la machine pendant la durée de la commande. Pour une machine personnelle le risque est faible. À étudier au jalon 1 : variables d'environnement `RCLONE_DRIVE_CLIENT_SECRET` ou écriture directe du `rclone.conf` en 0600 par `core/auth`.
- Même chose pour l'URL de connexion : elle contient un `state` aléatoire, sans secret. À ne pas journaliser par prudence.

### 2.3 Essai réel (client OAuth personnel, compte Google réel)

Lancé avec un script jetable `oauth_probe.sh` (supprimé du dépôt ensuite ; récupérable dans le commit `a1c22b7`) : les identifiants sont lus depuis le JSON téléchargé de la console Google, le jeton n'est écrit que dans un dossier temporaire privé, et seule sa **forme** est affichée.

- **Durée :** environ 10 secondes entre l'URL affichée et « Got code » (connexion + consentement).
- **stderr** (sans `--auth-no-open-browser`, rclone ouvre le navigateur ; le message devient « If your browser doesn't open automatically go to the following link: ... ») :
  ```text
  NOTICE: Make sure your Redirect URL is set to "http://127.0.0.1:53682/" in your custom config.
  NOTICE: If your browser doesn't open automatically go to the following link: http://127.0.0.1:53682/auth?state=...
  NOTICE: Log in and authorize rclone for access
  NOTICE: Waiting for code...
  NOTICE: Got code
  ```
- **stdout** (552 caractères, 3 retours à la ligne) : un bloc encadré, avec un objet JSON au milieu.
  ```text
  Paste the following into your remote machine --->
  {"access_token":"...","token_type":"Bearer","refresh_token":"...","expiry":"..."}
  <---End paste
  ```
  Clés : `access_token` (253 car.), `token_type` (6), `refresh_token` (127), `expiry` (35, date RFC 3339). Le `refresh_token` est bien présent : c'est lui qui permet les sauvegardes sans nouvelle connexion.
- **Extraction recommandée pour `core/auth` :** capturer stdout, prendre le premier `{` jusqu'au dernier `}`, valider que c'est du JSON avec un `refresh_token` non vide, puis le passer à `rclone config create ... token=<json>`. Ne pas dépendre des lignes d'habillage (« Paste the following... »), qui pourraient changer d'une version à l'autre.
- **Erreur rencontrée en chemin :** `403 access_denied` (« has not completed the Google verification process ») tant que le compte n'était pas déclaré testeur du projet en mode Testing. À traduire dans l'interface par un message clair (voir point 5 des décisions).

### 2.4 Non vérifié (reporté)

Justification : ces cas dépendent d'un état Google difficile à provoquer sur demande, et ne conditionnent pas l'architecture. Ils sont repris dans le test manuel guidé du jalon 1.

- appel réel à Drive (`rclone lsjson`) avec le `rclone.conf` dédié ;
- comportement si l'utilisateur ferme l'onglet ou refuse le consentement (rclone attend ; le CLI devra prévoir un délai maximum et pouvoir tuer le processus) ;
- message et code de sortie d'un jeton révoqué ou expiré (`invalid_grant`), pour l'état « Se reconnecter » ;
- expiration à une semaine en mode Testing : documentée par rclone, non observée.

### 2.5 Guide pour créer le client OAuth

À rédiger ensemble avec la personne qui maintient le projet (étapes de la console Google Cloud : projet, API Drive, écran de consentement, client « Application de bureau », passage en production). Les captures de ce guide serviront de base au « mode d'emploi du client OAuth » du jalon 5.

---

## 1. Sonde 1 — Icône de barre système Tauri sous Cinnamon

**Statut : ✅ confirmé, avec deux réserves d'ergonomie (voir « Limites observées »).**

### Méthode

1. Vérification sans interface : `org.kde.StatusNotifierWatcher` est présent sur le bus D-Bus de session (fourni par `xapp-sn-watcher`), `IsStatusNotifierHostRegistered = true`, et l'applet `xapp-status@cinnamon.org` est active dans le panneau.
2. Mini-application Tauri 2 (dossier `spikes/tray/`, jetable, supprimé du dépôt ensuite ; récupérable dans le commit `a1c22b7`) : icône, menu, changement d'icône / info-bulle / texte de menu toutes les 3 s, fermeture de fenêtre qui masque la fenêtre. Chaque événement est écrit sur la console.
3. Observation visuelle par la personne qui maintient le projet, croisée avec la console de l'application.

Dépendances de la sonde : crate `tauri` 2 avec les features `tray-icon` et `image-png`, et `tauri-build` 2. Le build complet prend environ 1 minute sur la machine d'essai. Rust 1.100, paquets système `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`.

### Résultats

| Vérification | Résultat |
|---|---|
| L'icône s'affiche dans le panneau Cinnamon | ✅ |
| Changement d'icône à l'exécution (5 couleurs d'état) | ✅ |
| Info-bulle mise à jour à l'exécution | ✅ |
| Texte d'une ligne du menu mis à jour à l'exécution (ligne d'état) | ✅ (voir limite 1) |
| Clic sur un élément du menu (`Open`, `Pause`) reçu par l'application | ✅ (`[menu] clicked: open`, `[menu] clicked: pause` dans la console) |
| Fermer la fenêtre la masque, l'application reste dans le panneau | ✅ (`[window] close requested -> hide`, processus toujours vivant) |
| `Open` rouvre la fenêtre masquée | ✅ |
| `Quit` | non cliqué : l'application a été arrêtée par SIGTERM |
| Événements de clic sur l'icône elle-même (`on_tray_icon_event`) | aucun reçu : sous Linux, seul le menu est exploitable |

L'enregistrement D-Bus a été vérifié : l'application apparaît dans `RegisteredStatusNotifierItems` (via `libayatana-appindicator`).

### Limites observées

1. **La largeur du menu ne s'adapte pas** quand le texte d'une ligne change : un texte plus long est tronqué. Conséquence pour le SPEC §5.1 : la ligne d'état (« Dernière sauvegarde : il y a 3 h ») doit rester **courte**, ou être réservée à un texte de longueur à peu près constante. À traiter au jalon 3.
2. **Pas d'événement de clic sur l'icône** : la fonction « clic gauche = ouvrir la fenêtre » n'est pas réalisable de façon fiable sous Linux. Tout passe par le menu, avec `Ouvrir CloudSave` en première position utile.
3. Avertissement de `libayatana-appindicator` à l'exécution : la bibliothèque est signalée comme dépréciée au profit de `libayatana-appindicator-glib`. Sans effet visible ; à surveiller lors des mises à jour de Tauri.

### Conséquence sur le SPEC

Le SPEC §5.1 est réalisable sous Cinnamon tel quel, **sans repli** : pas besoin de l'alternative XApp. La session de test était X11. Wayland n'a pas été testé, et ne concerne pas la cible v1.

## 5. Sonde 5 — Scope `drive.file` (facultative)

**Statut : ⏸️ reportée (décision : non bloquante pour le jalon 1).** Reprise possible plus tard avec le client OAuth existant, en le configurant avec `scope=drive.file`. La doc rclone liste les valeurs de `scope` (`drive`, `drive.readonly`, `drive.file`, `drive.appfolder`, `drive.metadata.readonly`). Non bloquant pour le jalon 1 (le SPEC la range dans le partage futur).

---

## Compléments du jalon 1

Constatations faites en écrivant le code (rclone 1.60.1, backend `local` sauf mention). Ce sont des **faits observés**, pas des hypothèses.

| Sujet | Constat |
|---|---|
| Journal sans `--log-file` | stdout reste **vide** ; tout le journal JSON sort sur stderr. Le message fatal final y est aussi, en texte brut avec horodatage (`2026/12/16 10:17:38 Failed to copy: ...`). Le CLI lit donc stderr (SPEC §4.6). |
| Lignes d'aperçu (`--dry-run`) | `{"level":"warning","msg":"Skipped copy as --dry-run is set (size 6)","object":"a.txt","size":6,"skipped":"copy"}` ; `"skipped":"delete"` pour les suppressions en `sync`. Les champs `skipped`, `object` et `size` suffisent, il ne faut pas lire `msg`. |
| Erreur par fichier | `{"level":"error","msg":"Failed to copy: ...permission denied","object":"secret.txt"}` : le champ `object` distingue l'erreur par fichier. Une ligne `"Attempt 1/1 failed with 1 errors..."` (niveau error, sans `object`) la suit : **ne pas** la compter comme erreur globale. |
| `- node_modules` ne suffit pas | Une règle de filtre `- node_modules` n'exclut **pas** le contenu du dossier (les fichiers sont envoyés). Il faut `- node_modules/**` en plus. Corrigé : deux règles par motif global (SPEC §4.7). Découvert par les tests de pipeline. |
| Noms « limites » | Dossiers `trailing ` (espace final), ` leading`, `.hidden`, `#hash`, `; semi`, `-dash` : tous exclus correctement par `- /<nom>/**`. |
| `rclone listremotes --long` | Affiche `nom:  type` sans aucun secret (testé avec un `client_secret` factice). Sert à connaître le type d'un remote (`local` ne demande pas de réseau). `rclone config show` et `config dump` restent interdits. |
| `rclone authorize` et variables d'environnement | `RCLONE_DRIVE_CLIENT_ID` / `RCLONE_DRIVE_CLIENT_SECRET` sont pris en compte (vérifié sans contacter Google : le lien local répond par un `302` dont l'en-tête `Location` contient le `client_id` de l'environnement). Le secret n'a donc pas à passer en argument. Réponse à la réserve de §2.2. |
| `flock` et `fork` | Un verrou `flock` est lié au fichier ouvert, et un `fork` en duplique le descripteur. Dans un programme à plusieurs threads, un autre thread qui lance un sous-processus fait paraître le verrou encore tenu quelques millisecondes après sa libération. Sans effet sur le CLI (un seul thread, descripteurs « close-on-exec »), mais cela a rendu les tests intermittents : ils attendent désormais brièvement. À garder en tête pour l'application Tauri (multi-threads). |
| « Text file busy » | Même cause pour l'exécution d'un script fraîchement écrit dans un test : `ETXTBSY`. Les tests concernés réessaient. |

### Test réel sur Google Drive (2026-12-16)

Fait par le mainteneur sur son compte, avec le client OAuth publié (non vérifié), rclone 1.60.1, dossier de test de 1 fichier, mode `copy`.

| Vérifié | Résultat |
|---|---|
| `core::auth` : `rclone authorize` piloté par variables d'environnement, jeton récupéré | ✅ |
| `rclone.conf` écrit à la main (INI) accepté par rclone | ✅ (`rclone about` répond : « Connection to Google Drive works ») |
| `dry-run` puis `run` réels sur Drive | ✅ `ok`, 1 fichier transféré, 0 erreur |
| `rclone.conf` en 0600, une seule section `[gdrive]`, `rclone.conf` habituel de l'utilisateur non modifié | ✅ |
| Aucun jeton ni secret dans les journaux ni dans `status.json` | ✅ (recherche par motifs, aucun résultat) |
| Accès révoqué dans le compte Google, puis `run` | ✅ état `error`, code de sortie 1, mais **mes marqueurs ne le reconnaissaient pas** (voir ci-dessous) |
| Reconnexion avec `connect` après révocation | ✅ la section `[gdrive]` est remplacée, `config.toml` inchangé, le navigateur ne s'ouvre plus qu'une fois |

Bug trouvé par ce test et corrigé : rclone affiche l'adresse `http://127.0.0.1:53682/` aussi dans la ligne de rappel « Make sure your Redirect URL is set to ... » ; elle était prise pour le lien de connexion et le navigateur s'ouvrait deux fois (la première sur une adresse terminée par un guillemet). Seul le lien contenant `/auth?` est maintenant transmis. Le test de `core::auth` rejoue les lignes réelles.

À noter : le navigateur par défaut de la machine d'essai affiche des erreurs `zygote ... Broken pipe` sur le terminal au moment de l'ouverture. Elles viennent du navigateur lancé par `xdg-open`, pas de notre code ; sans effet.

**Message réel d'un accès révoqué** (rclone 1.60.1, code de sortie 1, texte brut sur plusieurs lignes, aucune ligne JSON d'erreur) :

```text
Failed to create file system for "gdrive:CloudSaveTest": couldn't find root directory ID: googleapi: Error 401: Request had invalid authentication credentials. Expected OAuth 2 access token, login cookie or other valid authentication credential. See https://developers.google.com/identity/sign-in/web/devconsole-project.
More details:
Reason: authError, Message: Invalid Credentials
```

Les marqueurs de `TOKEN_MARKERS` incluent maintenant `autherror` et `invalid authentication credentials`. Le test `real_revoked_access_asks_for_reconnection` rejoue ce texte. `check_connection` (rclone about) utilise les mêmes marqueurs.

### Toujours non vérifié avec un vrai compte

Le code est écrit d'après la documentation de rclone ; les tests utilisent des lignes **fabriquées** (signalées dans les tests).

- **Message de la limite d'envoi journalière** (750 Go). `core::outcome` classe `quota_deferred` un code 7 dont le texte contient `uploadLimitExceeded`, `upload limit`, `rateLimitExceeded` ou `rate limit exceeded`. Raisonnement : avec `--drive-stop-on-upload-limit`, seule la limite journalière rend l'erreur fatale (code 7) ; les limites ordinaires sont réessayées par rclone. Non testable à la demande.
- **Jeton dont le `refresh_token` est refusé** (`invalid_grant`, « maybe it has expired », `config reconnect`) : marqueurs tirés de la documentation de rclone, pas observés. Le cas réel testé ci-dessus (accès révoqué, access token encore présent) donne un autre message, désormais reconnu.
- **Fermeture de l'onglet de consentement** : le délai maximum de 5 minutes et l'annulation sont testés avec un faux rclone, pas avec un vrai navigateur.
- **Coût de l'aperçu** : un `dry-run` sur un gros dossier Drive fait un listage complet ; coût en requêtes non mesuré (seulement 1 fichier essayé).
- **Perte de réseau en cours d'exécution** : classée `error` ou `warning` selon les erreurs rclone, pas `offline` (seul le test préalable produit `offline`).
- **`skip_on_metered`** : le champ existe dans la config mais n'est pas encore appliqué (prévu au jalon 2, avec les conditions du timer).

## Jalon 2 — Planification systemd

Sondes faites sur la machine d'essai (systemd 257, LMDE 7, session utilisateur Cinnamon), avec des unités transitoires (`systemd-run --user`) et `systemd-analyze`, puis un test contre le vrai systemd (`crates/core/tests/systemd_real.rs`, ignoré par défaut).

| Sujet | Constat |
|---|---|
| Syntaxe du calendrier | `*-*-* 12:30:00` (chaque jour) et `Mon *-*-* 12:30:00` (chaque lundi) sont acceptés par `systemd-analyze calendar`. Les jours s'écrivent `Mon Tue Wed Thu Fri Sat Sun`. |
| Unité inconnue | `systemctl --user show <unité> -p ...` **réussit** (code 0) avec `LoadState=not-found`, `ActiveState=inactive` et une échéance vide. Le code n'a donc pas à distinguer « inconnu » d'une erreur. |
| Prochaine échéance | `show ... -p NextElapseUSecRealtime --value` donne `Thu 2026-12-17 03:00:00 CET` en heure locale. L'option `--timestamp=` est **sans effet** sur `show` (utile seulement pour `status`). Le code lit la date et l'heure comme heure locale et ignore le jour et l'abréviation du fuseau (« CST » désigne trois fuseaux). `list-timers --output=json` existe en 257 mais n'a pas été retenu : sa disponibilité dans systemd 252 (LMDE 6) n'est pas vérifiée. |
| Délai du service | Un service `Type=oneshot` a `TimeoutStartUSec=infinity` par défaut. Écrit tout de même explicitement dans l'unité. |
| Modifier l'horaire d'un timer actif | `daemon-reload` ne suffit pas : il faut `restart` du timer. Vérifié (03:43 → 15:42 après changement). |
| Connexion facturée | `busctl --system get-property org.freedesktop.NetworkManager /org/freedesktop/NetworkManager org.freedesktop.NetworkManager Metered` → `u 4` ici (0 inconnu, 1 oui, 2 non, 3 probablement oui, 4 probablement non). Sans NetworkManager la commande échoue : traité comme « non facturée ». |
| `systemd-analyze --user verify` | Valide nos unités (service et timer) sans message. Utilisé dans un test unitaire (ignoré si la commande est absente). |
| Chemin de l'exécutable | systemd refuse `'`, `\` (et `"`) dans le chemin, même échappés. Dans `ExecStart`, `%` doit être doublé, mais **`$` ne doit pas l'être** (le journal montrait `$$HOME` pris tel quel). Trouvé par le test réel ; mes tests avec un faux `systemctl` ne pouvaient pas le voir. |
| Message d'erreur de `systemctl` | La première ligne est souvent informative (« Created symlink... ») et la raison vient après (« Job failed »). Le code affiche toutes les lignes. |
| Unités déjà présentes | La machine d'essai a un timer utilisateur d'un autre programme (`launchpadlib-cache-clean.timer`). Le code ne touche que les unités marquées `# Generated by cloudsave`. |

Constats du test manuel du 2026-12-16 (portable sur batterie, `ac_power_only = true` par défaut) :

- **`ConditionACPower=true` fonctionne, mais en silence.** `systemctl --user start cloudsave-test.service` rend la main sans erreur ; `systemctl --user status` indique « start condition unmet ... ConditionACPower=true was not met » et le journal « skipped, unmet condition check ». Le CLI n'est **pas lancé** : `status.json` reste inchangé (l'interface ne peut pas dire « ignoré : sur batterie »).
- **Conséquence à trancher** : un passage sauté sur batterie est perdu (le timer a bien déclenché ; `Persistent=true` ne rattrape que les déclenchements manqués par un arrêt). Un portable débranché à l'heure prévue ne sera donc sauvegardé qu'au passage suivant. Pistes (non implémentées) : (a) vérifier le secteur dans le CLI plutôt que dans l'unité, pour pouvoir écrire un état « ignoré » visible ; (b) un second déclenchement plus tard (`OnUnitInactiveSec`, ou un timer d'appoint) ; (c) laisser tel quel et l'expliquer dans l'interface.
- **La prochaine échéance bouge** (13:15:51, puis 13:06:30, puis 13:06:48 pour le même timer) : le délai aléatoire de `RandomizedDelaySec=1h` est vraisemblablement retiré à nouveau chaque fois que le timer est réarmé (par exemple après le démarrage du service). La valeur affichée est donc indicative.

Non vérifié :
- **Lancement réel à l'heure prévue** : non attendu (le délai aléatoire peut atteindre 1 h). Le service a été démarré à la main (`systemctl --user start`) par le test ; le déclenchement par le timer repose sur systemd.
- **Rattrapage `Persistent=true` après une mise en veille ou un arrêt** : non testé.
- **Rattrapage d'un passage sauté sur batterie** : voir ci-dessous (constat du test manuel).
- **systemd 252 (LMDE 6)** : seul 257 a été essayé. Les directives utilisées sont anciennes, mais aucune vérification sur 252.
- **Timers sans session ouverte** : les timers utilisateur ne tournent que pendant une session (pas de `enable-linger` en v1, SPEC §4.8).

## Jalon 3 — Coquille Tauri

Essais faits **sans toucher à votre bureau** : Xvfb + bus D-Bus privé (`dbus-run-session`) + `HOME` factice + gestionnaire de fenêtres `metacity` (pour fermer la fenêtre avec `wmctrl -c`) + `xdotool` pour cliquer. Binaire de débogage, rendu logiciel.

| Sujet | Constat |
|---|---|
| Masquer ou détruire la fenêtre à la fermeture | Masquée, la fenêtre garde le processus `WebKitWebProcess` : **~130-140 Mo** résidents (visible ou non, mêmes chiffres). Détruite, ce processus disparaît ; il reste le programme (~170 Mo en débogage, non mesuré en version finale) et `WebKitNetworkProcess` (~67 Mo). **Décision : détruire à la fermeture, recréer à la demande** (menu « Ouvrir », second lancement). Démarrer avec `--hidden` ne lance alors aucun WebKit. Coût : environ une demi-seconde à la réouverture (non mesuré précisément). |
| Garder l'application vivante sans fenêtre | Tauri quitte quand la dernière fenêtre se ferme. `RunEvent::ExitRequested { code: None }` (« dernière fenêtre fermée ») est refusé ; « Quitter » demande une sortie avec un code (`app.exit(0)`) et passe. Vérifié : le programme reste vivant après `wmctrl -c`. |
| Instance unique (`tauri-plugin-single-instance` 2) | Second lancement : sortie en 0,07 s, la fenêtre de la première instance est (re)créée. Un second lancement avec `--hidden` n'ouvre rien. Vérifié sous X11 avec metacity, **pas sous Cinnamon**. |
| `vue-i18n` sous CSP stricte | **Fonctionne** avec la CSP `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'` (sans `unsafe-eval`) : textes anglais, français, paramètres `{done}` rendus. Pas besoin de `@intlify/unplugin-vue-i18n`, aucune dépendance de plus. |
| Démarrage automatique | Entrée `~/.config/autostart/cloudsave.desktop` écrite par la case à cocher (clic réel), validée par `desktop-file-validate`, supprimée au second clic. |
| Chaîne complète | Clic « Sauvegarder maintenant » → commande Tauri → `cloudsave-cli run` → rclone (backend `local`) → `status.json` → surveillance (`notify`) → fenêtre mise à jour : vérifié, 5 fichiers copiés, état « À jour » affiché sans rafraîchir. |
| Configuration illisible | `config.toml` invalide (clé en double, provoquée par erreur dans mon script de test) : le bandeau d'erreur s'affiche dans la fenêtre avec le message de l'analyseur, l'icône passe en erreur, l'application ne plante pas. |
| Tâche « en cours » sans verrou | Un `status.json` qui dit `running` sans processus est affiché **« Interrompue »** (comportement voulu du jalon 1, revérifié dans l'interface). |
| Langue | `[settings] language = "fr"` écrit dans `config.toml` pendant que la fenêtre est ouverte : la fenêtre passe en français en moins de 3 s (via la surveillance du fichier). Pas de détection de la langue du système (décision de l'utilisateur). |
| `npm run tauri dev` | Fonctionne (`beforeDevCommand` compile aussi `cloudsave-cli`, car `tauri dev` ne construit que `src-tauri`). Le CLI Tauri réécrit `tauri-build = "2"` en `{ version = "2", features = [] }` dans `src-tauri/Cargo.toml` : écrit tel quel pour que `git status` reste propre. |
| Binaire compilé avec `cargo build` seul | Il charge `devUrl` (« Could not connect to localhost: Connection refused »). Il faut `--features custom-protocol` (ce que fait `npm run tauri build`). Piège pour les tests manuels et pour le futur paquet. |
| TypeScript 7 | `vue-tsc` plante avec TypeScript 7 (`ERR_PACKAGE_PATH_NOT_EXPORTED`) : `typescript` est épinglé en `~6.0`. À revoir quand `vue-tsc` le gérera. |
| Icônes | Sources SVG dans `src-tauri/icons/svg/`, PNG 64 px générés par `src-tauri/icons/generate.sh` (Inkscape). Nuage bleu + pastille de l'état (coche, flèche, point d'exclamation, croix, pause), lisibles sur fond clair et sombre. 64 px pour un écran à 192 dpi ; la netteté réelle dans le panneau n'est **pas** vérifiée. |

Non vérifié (à tester sur votre Cinnamon) :
- **L'icône de la barre système elle-même** : le bus privé n'a pas d'hôte StatusNotifier, donc rien n'a pu être observé (ni icône, ni menu, ni texte d'état, ni info-bulle). Le code reprend ce qui marchait dans la sonde 1 (`TrayIconBuilder`, `set_icon`, `set_text`).
- **Largeur du menu** : la sonde 1 avait vu que le menu ne s'élargit pas pour un texte plus long ; les lignes d'état font ≤ 28 caractères (testé), mais le comportement quand le texte change entre deux affichages (« À jour » → « 2 sauvegardes en échec ») n'est pas observé.
- **Délai de démarrage** : dans mon environnement isolé la première fenêtre met ~26-34 s à apparaître, à cause de `xdg-desktop-portal` qui attend un service de secrets absent. Sur une vraie session ce délai devrait disparaître ; non confirmé.
- **Mémoire en version finale** (`npm run tauri build`), et durée de réouverture de la fenêtre.
- **Démarrage à l'ouverture de session** réel (le fichier est valide, mais aucun login n'a été fait).
- **Écran HiDPI** : mise en page de la fenêtre non vue à 192 dpi.
- **Bouton « Sauvegarder maintenant » du menu de la barre** : même code que le bouton de la fenêtre (`start_all_backups` ne couvre que les tâches actives), non cliqué faute d'icône.

Limites connues :
- Enregistrer la langue **réécrit tout `config.toml`** : les commentaires écrits à la main sont perdus.
- Le premier démarrage sans configuration affiche « Aucune sauvegarde configurée » : les tâches se créent encore avec la ligne de commande (l'assistant est au jalon 4).

## Jalon 4 — Interface complète

Mêmes méthodes qu'au jalon 3 (Xvfb, bus privé, `HOME` factice, metacity, xdotool, captures), avec un faux « Drive » (backend `local`) et, pour l'assistant, un remote `type = drive` aux identifiants factices. Aucun nouveau paquet Rust ni npm : navigateur de dossiers écrit à la main, tests du frontend avec `node:test`.

| Sujet | Constat |
|---|---|
| Commandes lentes | Une commande Tauri synchrone tourne sur le fil qui dessine la fenêtre. Lister Drive ou mesurer un dossier doit être `async` + `spawn_blocking`, sinon la fenêtre gèle. Fait pour toutes les commandes qui lancent rclone ou parcourent le disque. |
| Arbre d'exclusions | Chargement paresseux, un niveau à la fois ; états inclus / exclu / hérité / partiel ; exclure un dossier supprime les règles devenues inutiles en dessous. Dossiers écartés d'office (`.nobackup`, `CACHEDIR.TAG`, motifs globaux) grisés avec la raison. Testé dans l'interface réelle et par 8 tests unitaires (`npm test`). |
| Estimation de taille | Calculée à la demande, dossier par dossier, via une file (`sizeQueue.ts`) pour ne pas parcourir tout le disque d'un coup. |
| Aperçu | « Que copierait-on ? » = `--dry-run` rclone, même filtre que la vraie exécution. Affiche aussi la ligne de commande exacte. |
| Dossier Drive inexistant | `rclone lsjson` rend le code 3 : traité comme liste vide (la première sauvegarde crée le dossier). |
| Jeton expiré | Détecté (`TokenExpired`) et affiché avec un message clair et un lien vers « Reconnecter ». Vu dans l'assistant et les réglages avec le faux remote. |
| Enregistrement et systemd | La configuration est enregistrée **avant** de demander le timer. Si systemd refuse, la tâche existe quand même et un bandeau d'avertissement l'explique (`SavedJob.schedule_error`). Découvert parce qu'un échec ressemblait à « rien ne se passe ». |
| Connexion Google | `rclone authorize` piloté par l'application, le navigateur est ouvert par `xdg-open` (adresses locales uniquement). Remote existant d'un autre type : refus d'écraser. « Annuler » arrête rclone et l'interface passe à « connexion annulée » (vérifié). |
| Délais réseau | `lsjson` et `about` reçoivent `--contimeout 10s --timeout 20s` : sans cela, un réseau coupé laissait la fenêtre attendre plusieurs minutes. Non éprouvé avec un vrai réseau coupé. |
| Journal | Relit les journaux d'exécution (marqueurs `# … run|dry-run job …`, `# finished: state=…`). Un passage sans ligne de fin est « interrompu », ou « en cours » si le verrou est tenu. |
| Piège de test | Dans la session de test, « Se connecter avec Google » ouvre un **vrai Firefox** qui recouvre la fenêtre : mes premiers clics sur « Annuler » tombaient dessus et semblaient ne rien faire. Ce n'était pas un défaut de l'application. |

Non vérifié (à tester sur votre Cinnamon) :
- **Navigation réelle dans Google Drive** (seul le chemin « jeton expiré » a été vu) et la **connexion Google complète** dans le navigateur.
- **Éléments « Pause » et « Journal » du menu de la barre système** (même raison qu'au jalon 3 : pas d'hôte StatusNotifier).
- **Écran HiDPI**, et le **coût de l'estimation de taille** sur un très gros disque.
- **`navigator.clipboard`** dans la vue web (bouton de copie du rapport du journal ; en cas de refus, le texte reste sélectionnable).
- Les dossiers cachés apparaissent dans le navigateur de dossiers (choix : on ne les masque pas, on exclut plutôt qu'on n'inclut).

Limites connues :
- Le bouton « Retour » de l'assistant déplace les boutons du pied de page.

## Fichiers en cours de transfert (hors jalon)

Sonde faite avec rclone 1.60.1 et le backend `local`, débit limité (`--bwlimit 20M`), `--use-json-log --stats 1s`.

| Constat | Détail |
|---|---|
| `stats.transferring` | Tableau présent dans chaque ligne de stats **tant qu'un transfert est en cours**, **absent** sinon (dernière ligne, ou rien à envoyer). Un champ absent est donc normal (`#[serde(default)]`). |
| Contenu d'une entrée | `name` (chemin relatif à la source, avec espaces, accents et crochets intacts), `bytes`, `size`, `percentage`, `speed`, `speedAvg`, `eta`, `group`. On ne garde que `name`, `bytes` et `size` ; le pourcentage est recalculé. |
| Taille inconnue | rclone documente `-1`. Non observé ici ; les champs sont signés pour qu'une telle ligne ne devienne pas illisible (test avec une ligne **inventée**, signalée comme telle). |
| Fréquence | Une mise à jour toutes les 5 s (`--stats 5s`), comme la progression globale. |

Choix : au plus 5 fichiers (`MAX_ACTIVE_FILES`) dans `status.json`, champ `progress.active`. Un `status.json` plus ancien, sans ce champ, se relit sans erreur (test). Affichage : une ligne par fichier sous la barre de la carte du job.

Vérifié de bout en bout : `cloudsave-cli run` sur un job `local` limité à 20 Mo/s ; `status.json` contient les 4 fichiers en cours avec des octets qui progressent d'un relevé à l'autre. **Non vérifié** : l'aspect de la liste dans la fenêtre (HiDPI, noms très longs) et le comportement sur Drive (le champ vient du moteur d'accounting de rclone, donc attendu identique).

## Bouton « Arrêter » (hors jalon)

Constat qui l'a motivé (essai réel sur Drive) : **« Pause » n'arrête pas une sauvegarde en cours**, elle écrit seulement `paused = true` pour les passages suivants ; le `rclone` lancé continuait d'envoyer.

Choix : l'application demande à **rclone** de s'arrêter (SIGTERM), sans toucher au CLI. Le CLI voit rclone se terminer (code de sortie `None`, signal) et écrit lui-même l'état `interrupted`, comme pour toute autre coupure. Rien n'est supprimé ; le passage suivant reprend (rclone saute les fichiers déjà à jour).
- Le numéro du processus rclone est écrit dans le fichier de verrou du job (`jobs/<id>.lock`) après le lancement, et effacé à la fin. Il n'est lu que si le verrou est **tenu** : le numéro d'une exécution morte ne sert jamais.
- Le signal passe par la commande système `kill -s TERM <pid>` (tableau d'arguments, pas de shell) pour ne pas ajouter de dépendance (`libc`, `nix`) pour un seul signal.
- `cloudsave-cli stop <job>` fait la même chose en ligne de commande ; le bouton « Arrêter » remplace « Sauvegarder maintenant » tant que le job tourne.

Vérifié : test d'intégration avec un faux rclone qui dort 30 s (arrêt, état `interrupted`, plus rien en cours), et essai réel `cloudsave-cli run` puis `stop` avec un rclone `local` ralenti. **Non vérifié** : le bouton dans la fenêtre, et l'arrêt d'un envoi vers Drive pendant un gros fichier (rclone doit abandonner proprement le transfert en cours ; on suppose qu'un fichier inachevé est renvoyé en entier au passage suivant, sans l'avoir vérifié). Limite : un arrêt demandé alors que l'exécution vérifie encore le réseau attend jusqu'à 10 s que rclone soit lancé.

## Reproduire les essais

Les essais locaux n'ont besoin que de rclone. Dans un dossier temporaire :

```bash
# Statistiques JSON
mkdir big && head -c 3000000 /dev/urandom > big/f1.bin
rclone copy big bigdst --use-json-log --stats 1s --log-level INFO --bwlimit 2M --log-file stats.log

# Flag inexistant
rclone copy src dst --exclude-caches        # -> unknown flag, code 1

# max-delete : N fichiers supprimés puis code 7
mkdir empty dst && for i in $(seq 1 20); do echo $i > dst/o$i.txt; done
rclone sync empty dst --max-delete 2; echo $?; ls dst | wc -l    # 7 puis 18

# Authorize avec faux identifiants (annuler avec Ctrl+C)
rclone authorize drive FAKEID FAKESECRET --auth-no-open-browser
```
