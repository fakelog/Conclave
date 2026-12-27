# Изменения относительно строгого аудита stage68

Базовая матрица [Dot 1:1](DOT-1TO1.ru.md) фиксирует исходный срез stage68
(26 RPC: 2 E, 19 P, 4 M, 1 S). Она сохранена для воспроизводимости.
Ниже — обновление **stage81**, commit
`7d5bdc338e467b7b2363bee9b7a609af4e7970f5`, с доказанным объёмом
работ. Это не процент готовности и не проверка живого сервиса.

| Строка базового аудита | Что реализовано после stage68 | Оставшиеся расхождения |
|---|---|---|
| RPC 6 deleteDot, 19 deletePage | CLI/GPUI раздельный preview/confirm, закреплённая цель, fresh roster, one-shot DELETE, тестовый HTTP; M → P | Различия при удалении активного/primary/unpinned профиля намеренно сохраняются; receipt не является независимым полным удалением |
| RPC 10 cancelTurn | Native App-Server interrupt по известному thread/turn ID и раздельным ACK/terminal, журнал Unknown при потере связи; P | Не переносим автоматический runtime pause/resume в Calpico; Native GUI ещё в работе |
| RPC 12 listRoomMessages, 14 sendMessage | Calpico/SSE/Celsius typed scoped read, native App-Server CLI/thread/start/resume/read + turns и отдельный journal, generic files review SHA и durable send, group owner и стабильный ID incoming. P | Calpico не доказывает каузальную связь ответа с отправленным request ID; ACK не reply, непроверенный следующий cursor не угадываем; video/widgets/complete media/GUI Native ещё не закончены |
| RPC 13 setMode | Явные Native CLI commands и отдельная persistent timeline; M → P | Native GUI и модель активного режима в интерфейсе в работе; нет автоматической миграции Calpico или schedules |
| RPC 23 exportMemory | Fast Markdown с account-wide /memories, проверенным root goal и bounded local history, explicit private new file 0600; P | Deep compilation/import/restore и полная семантика memory ещё не заявлены |
| Shared GUI: Markdown, Prompt library | Native renderer direct assistant, безопасный Markdown без непроверенных widget actions, шаблоны CRUD/pin/search/вставка черновика; M → P | Не все upstream widgets/variable/slash semantics; rich group renderer, in-chat search/focus ещё не полностью равноценны |
| Shared GUI: Media/preview | До 8 generic files, 16 MiB/file, 32 MiB/batch; immutable approved receipts, raw bytes/session only; saved plaintext preview ≤64 KiB | Это локальные пределы DotPool, не заявленные пределы ChatGPT; нет полной видео/PDF/lightbox семантики, generic group attachments не заявлены |
| Shared GUI: account/quotas, schedules, credentials | Usage panel; durable credential fence, edit/pause/rearm/history schedules; group membership pauses direct jobs; no direct duplicate route | Нет полного remote auth identity/refresh, cross-account historical quota dashboard, server automation compatibility |
| Group chat (изменение по прямому запросу пользователя) | Единственный владелец локального диалога: group/DM. Старые приватные записи видны локально, не пересылаются другим ботам; новые Dot наблюдения dedup по owner/member/remote ID. При выходе DM восстанавливается. Explicit membership epoch + durable group send ACK; unattended legacy conflicts block. | Не заявлен автоматический Dot→Dot handoff по Calpico без подтверждённой каузальной связи. Ручной выбор сообщения и target — следующий срез. Не добавляем произвольные циклы. |

## Проверки stage81

- Linux core: 173 unit + 19 subprocess = **192/192**; strict Clippy,
  native GUI check и связанный бинарник успешно.
- Actual localhost group fixture: 7 HTTP requests, два синтетических Dot.
  Exact room/workspace/bearer, durable Sending и accepted ID, обновления и
  дедуп, отсутствие передачи private prejoin content, stale callback после
  выхода/повторного входа отклонён. Не реальный сервис.
- Real GPUI offscreen suite: **3/3** (direct layout, navigation, group membership);
  1400×1000 logical / 2800×2000 physical, scale 2. Реальные pointer clicks:
  join → скрытый DM → группы/история без дубликатов → настройки → leave → DM.
  Нативный видимый физический экран и реальные аккаунты не проверялись.
- Linux AppImage: **stage81 exact** x86_64 Type2, 45 984 248 bytes, SHA256
  `35f539c8524f278916edc78401bbd133a7c611b81bbf09e14e8157dce256d50e`, glibc ≥2.39. Actual extraction and --appimage-extract-and-run --cli status with clean env and fresh HOME/XDG (0 accounts/messages/rooms). FUSE/physical GUI/real accounts not tested. Packaging tests 2/2. 
- Пользователь явно отложил Slack, Windows/macOS и другие провайдеры.
  Проверять реальные подключения запрещено по прямому указанию.

Не считать локальные доказательства полной 1:1 совместимостью. Приоритет:
Native GUI, точная локальная история, медиаконтролы, явная ручная передача
между членами группы, дальнейшая проверка AppImage.

## Stage 92 — следующая проверенная функциональная дельта

- Native AppServer: отдельный режим GPUI/CLI, явный существующий поток и
  создание/возобновление после review, модель/effort по наблюдаемой записи
  каталога, долговечная общая запись запроса и каждого события до следующего
  события. Реальный loopback WS (4 сценария + отдельный scope guard);
  ACK, результат, прерывание ACK/terminal и crash Unknown различаются.
  Timeline локально по выбранному native thread, карточки observed tools,
  фильтры, pagination и локальное удаление терминальной записи по review.
- Group: один owner, членство/credentials по durable epoch, prior/legacy
  projection immutable. Ручной выбор точного получателя (кнопки
  one/multiple/all и строгие explicit @), review и forward явно выбранного
  текста, не старой приватной истории. Uncorrelated Calpico response не
  запускает каузальную автоматическую передачу; это известная граница.
- Outbox: локальный журнал прямой доставки, queued/sending/Unknown/Accepted
  отдельно от assistant; local review Unknown не подтверждает доставку,
  не удаляет evidence, не повторяет отправку. Реальный UI smoke.
- Media: точные имя/MIME/size/SHA файлов и prompt в native UI; real offscreen
  fixture. Скачанное изображение PNG/JPEG preview строится из immutable
  saved bytes (с отдельным bounded normalized preview), не из повторного
  чтения пути. Исходный файл сохранён побайтово.
- Direct transcript search: Unicode case folding, exact message UUID,
  next/previous, filter, actual GPUI scroll/focus; local-only.
- AppServer model roster содержит optional metadata по публичной схеме;
  отсутствие поля не является подтверждённым default. GPUI actual pointer
  regression выявила collapsed scroll viewport и проверила исправление.
- Реальные подключения запрещены пользователем и не выполнялись.
  Свежий AppImage stage81 остаётся последним упакованным проверенным
  артефактом; перед новой сборкой проверяем текущий этап.

Подробные исходные доказательства и fixture counts указываются отдельно
в журнале разработки. Не выводить процент полной совместимости из числа
тестов или LOC.
