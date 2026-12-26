# Rostglas

Ein eigener Windows-Desktop in Rust mit Glas-Look: Leiste, Startmenü und Suche.
*A custom Windows desktop shell in Rust with a glass look.*

> **Frühe Baustelle.** Bisher ist das fast unverändertes WinRust (Entwicklungsstand vom 26.12.2026). Es gibt noch keine fertige Version zum Herunterladen.
> *Early work in progress, still almost unchanged WinRust (development state of 2026-12-26). No releases yet.*

## Herkunft / Credits

Rostglas ist eine **inoffizielle** Abwandlung von [WinRust](https://github.com/HuhDept/WinRust) von Lemxy und den [Mitwirkenden](CONTRIBUTORS.md). Der allergrößte Teil des Codes stammt von dort. Das WinRust-Team hat mit Rostglas nichts zu tun, Fehler in Rostglas bitte nicht dort melden.
*Unofficial fork of WinRust. Please do not report Rostglas bugs upstream.*

Die ursprüngliche Beschreibung steht in [README.winrust.md](README.winrust.md). Die Links dort führen zum Original.

## Was anders ist

- Auto-Update ist aus und zeigt nicht mehr auf die WinRust-Releases, damit das Original diese Version nicht überschreibt.
- GitHub baut nur die x64-Version.

## Geplant

- Glas-Look für Leiste, Startmenü und Suche
- Musik, Busplan und ein kleines Claude-Fenster in der Leiste
- Insel am oberen Bildschirmrand

## Warnung

Rostglas greift tief in Windows ein (Taskleiste, Suche, Explorer) und ist nicht signiert. Benutzung auf eigene Gefahr.

## Lizenz

Wie WinRust wahlweise [MIT](LICENSE-MIT) oder [Apache-2.0](LICENSE-APACHE).
