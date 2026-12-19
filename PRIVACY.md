# Privacy policy: Subtrans Link and Subtrans

Subtrans Link is a Chrome extension that works with Subtrans, an app on your Mac that shows
translated Netflix subtitles. Both run only on your computer.

## What Subtrans Link handles

- On netflix.com pages, it reads which subtitle tracks the Netflix player was given, the subtitle
  file of the chosen track, and the position of the video.
- It sends these only to the Subtrans app on the same computer, over `ws://127.0.0.1:47321`. That
  address cannot be reached from outside the computer.
- It stores one value in Chrome's local extension storage: the version it last reloaded to, so an
  update never repeats itself.

## What it does not do

- It collects no personal data, no browsing history and no account details.
- It sends nothing to the developer or to any server. There is no analytics and no tracking.
- It does not sell, share or transfer any data, and it uses none for advertising or credit.
- It does not touch the video, the audio, the DRM, or Netflix's own requests.

## The Subtrans app

The app translates the subtitles with a model that runs on your Mac. It downloads that model once
from Hugging Face; after that it needs no network. It keeps its translations and a log in your
user Library folder, on your computer only.

## Permissions

| Permission | Why |
|---|---|
| `*://*.netflix.com/*` | Read which subtitle tracks the player was given, and the video position |
| `*://*.nflxvideo.net/*` | Download the subtitle file the player uses |
| `http://127.0.0.1:47321/*` | Talk to the Subtrans app on the same computer |
| `storage` | Remember which version it last reloaded to |

## Contact

Questions: open an issue at <https://github.com/zhecho/subtrans/issues>.
