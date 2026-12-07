<p align="center">
  <img src="assets/brand/stock-portfolio.png" alt="Иконка Stock Portfolio" width="112" height="112">
</p>

<h1 align="center">Stock Portfolio</h1>

<p align="center">Учёт портфеля акций Московской биржи в Windows</p>

<p align="center">
  <img src="assets/brand/stock-portfolio-windows11.svg" alt="Windows 11 x64">
  <img src="assets/brand/stock-portfolio-windows10.svg" alt="Windows 10 22H2 x64">
  <img src="assets/brand/stock-portfolio-tests.svg" alt="Пройденные тесты этапа 5">
</p>

<p align="center">
  <a href="https://github.com/DragonSavA/wealthfolio/releases/latest"><strong>Скачать установщик</strong></a> ·
  <a href="https://github.com/DragonSavA/wealthfolio/actions/workflows/build-windows.yml">Пробные сборки</a> ·
  <a href="https://github.com/wealthfolio/wealthfolio">Исходный проект Wealthfolio</a>
</p>

## Возможности

- **Портфель и журнал сделок.** Записывайте покупки и продажи, импортируйте операции из CSV, смотрите позиции, себестоимость и доходность.
- **Московская биржа.** Тикеры MOEX идут первыми в поиске, а котировки новой бумаги подгружаются после сохранения. Бумаги можно просматривать с логотипами и индустриями, а историю котировок — на графике.
- **Фоновые обновления.** Выберите интервал от 1 часа до суток. При входе в Windows приложение запускается в трее. Из трея можно открыть портфель, обновить котировки или завершить работу.
- **Оповещения.** Уведомления Windows и журнал показывают сильное движение цены от предыдущего закрытия. Начальный порог — 10%. Отдельные обязательные лимиты покупок показывают уведомление, диалог и плашку в основном окне.
- **Русский интерфейс.** При первом запуске выберите оформление и добавьте брокерский счёт. Приложение выбирает русский интерфейс, RUB, регион и часовой пояс Windows. Полные настройки доступны в продвинутом режиме.

## Установка

1. Скачайте x64-установщик `.exe` со страницы последнего релиза и запустите его. Для сборки с конкретного коммита скачайте и распакуйте артефакт **stock-portfolio-windows-x64** в Actions.
2. Запустите Stock Portfolio с рабочего стола и настройте первый счёт. Данные хранятся в отдельном локальном профиле.
3. Откройте **Настройки → Котировки и уведомления**, чтобы выбрать интервал и порог. Проверка и установка версий форка доступны через **Настройки → О программе** в сборках с настроенным ключом обновлений.

Целевые системы — Windows 11 x64 и Windows 10 22H2 x64. Проверка установщика на Windows 10 22H2 входит в приёмку.

## Стек и архитектура

**React и TypeScript** отвечают за интерфейс. **Tauri 2 и Rust** выполняют фоновые задачи и работу с Windows. Сделки, котировки, настройки и журнал событий хранятся в **SQLite**.

- MOEX ISS поставляет поиск, задержанные котировки и дневную историю. Корень НУЦ встроен в TLS-клиент для `iss.moex.com` и используется при запросах к нему.
- Finrange получает запрос по тикеру. Фоновая задача берёт логотип и отрасль из верхнего результата при точном совпадении бумаги, а отрасль сопоставляет с GICS. Сбой источника оставляет доступными сохранение операции и котировки. Ручные правки имеют приоритет.
- Фоновый цикл использует координатор Wealthfolio. Плановые и ручные проверки делят очередь, а Windows получает оповещения о новых событиях. Форк обновляется через подписанные установщики NSIS в GitHub Releases.

## Разработка

Нужны Microsoft C++ Build Tools, WebView2, Perl и версии Rust, Node.js и pnpm из файлов проекта. [Требования Tauri](https://v2.tauri.app/start/prerequisites/)

```powershell
pnpm install --frozen-lockfile
pnpm build:types
pnpm tauri dev
pnpm tauri build --target x86_64-pc-windows-msvc --bundles nsis -- --locked
```

Счётчик в начале README охватывает проверки провайдера MOEX, монитора котировок, интерфейса и скрипта выпуска в этапе 5.

<details>
<summary>Выпуск подписанного релиза</summary>

Один раз сгенерируйте ключ на своём компьютере и сохраните приватный файл вне репозитория.

```powershell
pnpm tauri signer generate -w "$HOME\stock-portfolio-update.key"
```

В **Settings → Secrets and variables → Actions** добавьте переменную `STOCK_PORTFOLIO_UPDATER_PUBLIC_KEY` с содержимым файла `.pub`, секрет `TAURI_SIGNING_PRIVATE_KEY` с содержимым приватного файла и секрет `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` с паролем ключа. Храните этот ключ для следующих выпусков. [Подпись обновлений Tauri](https://v2.tauri.app/plugin/updater/)

После попадания нужного коммита в форк отправьте тег. Первый запланированный выпуск — `v.3.13.2-ext.1`.

```powershell
git tag -a v.3.13.2-ext.1 -m "Stock Portfolio 3.13.2-ext.1"
git push origin v.3.13.2-ext.1
```

Workflow принимает `v.3.13.2`, `v3.13.2` и теги с суффиксом SemVer. После успешной сборки он публикует установщик, подпись и `latest.json`. Для следующих выпусков используйте возрастающие версии.

</details>

Разработал DragonSavA с помощью Codex. Основа приложения — [Wealthfolio](https://github.com/wealthfolio/wealthfolio). Лицензия [AGPL-3.0](LICENSE).
