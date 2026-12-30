# Skill di turboPDF

Tutte in `.claude/skills/`, valide solo per questo progetto.

## Create per il progetto

| Skill | Scopo |
|---|---|
| `turbopdf-architecture` | Crate, processi, licenze, budget, come aggiungere un'operazione |
| `turbopdf-render-pipeline` | Tasselli, cache, zoom, diagnosi degli scatti |
| `turbopdf-pdf-editing` | Modifica, salvataggio, censura, firme |
| `turbopdf-convert-ocr` | Formati, OCR, batch |
| `turbopdf-glass-ui` | Interfaccia, materiali, vetro, accessibilità |
| `turbopdf-verify` | Corpus, controlli, benchmark, rilascio |

Corrette dopo la fase 0 e durante le fasi 1–5 con ciò che le prove hanno smentito (`LEZIONI.md`).

## Esterne, copiate a revisione fissa il 2026-12-28

| Skill | Origine | Commit | Licenza |
|---|---|---|---|
| `gpui-kit`, `gpui-kit-design-guides` | `longbridge/gpui-kit` | `a5cce8d405cc` | Apache-2.0 |
| `rust-best-practices` | `apollographql/skills` | `7bb647573781` | MIT |
| `rust-testing`, `windows-desktop-e2e` | `affaan-m/ECC` | `1ac9ecb17852` | MIT |

Contengono solo Markdown, nessuno script. Una ricerca di comandi di rete, credenziali e istruzioni sospette non ha trovato nulla. Non si aggiornano da sole.

## Già installate a livello utente e utili qui

`ui-animation`, `design-motion-principles`, `software-architecture`. Per l'assistente: `claude-api`, inclusa in Claude Code.

## Scartate

| Skill | Motivo |
|---|---|
| `liquid-glass-design`, `swiftui-liquid-glass` | Solo per SwiftUI e iOS |
| `wgpu-shaders` | Produce video, non interfacce |
| `rust-async-patterns` | Basata su Tokio; GPUI ha il proprio esecutore |
| `rust-skills` | Si sovrappone a `rust-best-practices` |
| `tauri*` | Interfaccia web: tecnologia non scelta |

## Skill generale nata da questo progetto

`interfacce-su-misura`, nella cartella personale delle skill: metodo, contratto di personalizzazione, accessibilità di programma e documenti, verifica. Vale in ogni progetto; qui `turbopdf-glass-ui` prevale sui dettagli.
