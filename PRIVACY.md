# Privacy Policy — grive drive

_Last updated: 2026-12-14_

"grive drive" (the application, also called CloudSave while its name is still a working name) is a free, open-source desktop application for Linux, developed by an individual developer. Its source code is published at <https://github.com/hibol/griveDrive>. This policy explains what happens to your data when you use it.

## What the application does

grive drive copies a local folder that you choose to a destination folder in **your own Google Drive**, on a schedule that you choose. To do so it asks you to sign in to your Google account and to grant access to Google Drive.

## Google user data the application accesses

| Data | Why it is needed |
|---|---|
| Google OAuth token (access token and refresh token) | To stay signed in, so scheduled backups can run without asking you to sign in again. |
| Names, sizes, modification times and checksums of files and folders in the destination folder of your Drive | To detect which local files are new or changed, so only the differences are uploaded. |
| Content of the local files you chose to back up | To upload it to your Drive. |
| Folder names in your Drive | To let you pick the destination folder. |

The requested permission is the Google Drive scope `https://www.googleapis.com/auth/drive`. The application needs to see files that already exist in the destination in order to compare them with your local files. Apart from listing folder names so you can pick the destination, the application only works inside the destination folder you configure. It does not read the content of, modify or delete other files of your Drive, and it never deletes files on Drive unless you explicitly select the "mirror" mode and confirm it.

## Where your data goes

- **To Google Drive only.** Files are transferred directly from your computer to Google Drive, using the open-source tool [rclone](https://rclone.org), which the application runs on your machine.
- **Nowhere else.** The developer does not operate any server for this application. There is no account, no analytics, no telemetry, no advertising, and no tracking. Your files, your file names and your Google credentials are never sent to the developer or to any third party.
- The developer cannot see your Google account, your token or your files.

## How your data is stored on your computer

- The OAuth token and the OAuth client credentials are stored **only** in a configuration file on your computer, in the application's own directory (`~/.config/<application>/rclone.conf`), readable only by your user account (permissions `0600`).
- They are never written to log files, error messages or the user interface.
- Backup state and logs are stored locally, in your user directory, and contain file names and error messages but no credentials.

## Limited Use

The use and transfer to any other app of information received from Google APIs will adhere to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements. In particular, information received from Google APIs is used only to provide the backup feature described above. It is not used for advertising, not sold, not shared with others, and not read by humans.

## Your choices and how to delete your data

- **Revoke access at any time** at <https://myaccount.google.com/permissions>. After that, the stored token stops working.
- **Delete the local credentials** by deleting the application's `rclone.conf` file, or by uninstalling the application and removing its configuration directory.
- **Files already uploaded** stay in your Google Drive until you delete them yourself in Google Drive; the application does not delete them (except in the explicit mirror mode).

## Children

The application is not directed to children.

## Changes to this policy

If this policy changes, the new version will be published in this repository with an updated date. The history of changes is visible in the repository.

## Contact

Please open an issue at <https://github.com/hibol/griveDrive/issues>.
