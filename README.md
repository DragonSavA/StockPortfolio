# Портфель акций для Windows

Приложение для локального учёта акций Московской биржи. В нём можно записывать покупки и продажи, импортировать сделки из CSV, смотреть состав портфеля и обновлять котировки через MOEX ISS. Котировки поступают с задержкой.

Доработка форка — DragonSavA с помощью Codex. [Исходный проект Wealthfolio](https://github.com/wealthfolio/wealthfolio)

## Пробная сборка Windows

1. Откройте завершённую сборку **Build Windows Installer** для нужного коммита. [Сборки Windows](https://github.com/DragonSavA/wealthfolio/actions/workflows/build-windows.yml)
2. Скачайте артефакт **stock-portfolio-windows-x64**, распакуйте архив и запустите установщик `.exe`. Приложение устанавливается под именем **Stock Portfolio** и использует свою папку данных.
3. Выберите оформление и добавьте брокерский счёт. На новом профиле Stock Portfolio выбирает русский интерфейс, RUB, регион и часовой пояс Windows. Провайдер **Moscow Exchange** включается автоматически.
4. При поиске бумаги результаты Московской биржи идут первыми. Выберите листинг **MISX**, например `SBER @ MISX`. Для новой бумаги MOEX в рыночном режиме приложение запрашивает котировку сразу после сохранения. В меню бумаги есть ручное обновление.

В основном меню доступны **Портфель**, **Операции**, **Ценные бумаги** и **Настройки**. Все настройки Wealthfolio, включая рыночные данные, доступны через **Настройки → Общие → Продвинутый режим**.

В **Настройки → Лимиты покупок** видны расходы и четыре порога. Превышение вызывает уведомление Windows, диалог и плашку в приложении. Установленные пороги можно только снижать.

Корневой сертификат НУЦ встроен в приложение и используется только для запросов к `iss.moex.com`. Пользовательскую и системную конфигурацию сертификатов менять не требуется. При проблеме с соединением в журнале приложения ищите сообщение `MOEX ISS TLS certificate verification failed`.

GitHub Actions собирает x64 NSIS-установщик после push в ветку. Доступен и ручной запуск. При первом запуске GitHub может попросить включить Actions в настройках форка. Пробные установщики не подписаны, новые сборки скачиваются из Actions.

## Разработка на Windows

Нужны Rust с целью `x86_64-pc-windows-msvc`, Microsoft C++ Build Tools, WebView2 и Perl для сборки OpenSSL. Версии инструментов заданы в [rust-toolchain.toml](rust-toolchain.toml), [.node-version](.node-version) и [package.json](package.json). [Требования Tauri](https://v2.tauri.app/start/prerequisites/)

```powershell
pnpm install --frozen-lockfile
pnpm build:types
pnpm tauri dev
```

Сборка установщика из терминала Windows.

```powershell
pnpm tauri build --target x86_64-pc-windows-msvc --bundles nsis -- --locked
```

Установщик появится в `target/x86_64-pc-windows-msvc/release/bundle/nsis/`.

## Лицензия

[AGPL-3.0](LICENSE). Wealthfolio is a trademark of Teymz Inc. Репозиторий представляет собой независимый форк.
