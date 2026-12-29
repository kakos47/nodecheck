# Сторонние зависимости

- CLI и библиотека используют стандартную библиотеку Rust.
- Только на Windows подключается `windows-sys = 0.59.0`: [версия пакета](https://docs.rs/crate/windows-sys/0.59.0), [исходный пакет](https://docs.rs/crate/windows-sys/0.59.0/source/), [проект Microsoft](https://github.com/microsoft/windows-rs).
  Источник пакета содержит файлы MIT и Apache-2.0; семейство распространяется
  по выбору MIT или Apache-2.0.
- Cargo.lock фиксирует `windows-targets 0.52.6` и целевые пакеты
  `windows_aarch64_gnullvm`, `windows_aarch64_msvc`, `windows_i686_gnu`,
  `windows_i686_gnullvm`, `windows_i686_msvc`, `windows_x86_64_gnu`,
  `windows_x86_64_gnullvm`, `windows_x86_64_msvc` той же версии. Это
  пакеты того же upstream windows-rs. Метаданные текущего семейства
  [windows-targets](https://crates.io/crates/windows-targets) и
  [windows_x86_64_msvc](https://crates.io/crates/windows_x86_64_msvc)
  указывают MIT OR Apache-2.0; полные тексты каждой зафиксированной старой
  версии ещё следует подтвердить из скачанных crates перед распространением EXE.
- В исходном архиве нет сторонних картинок, шрифтов или иконок;
  GUI использует стандартный системный IDI_APPLICATION.

Сторонние исходники, импортные библиотеки и бинарники не включены в
этот пакет. Перед выпуском бинарников собрать точные уведомления
зависимостей из пакетов Cargo.lock.
