# Adding a language

Each JSON file is a complete catalog for the window, tray, desktop launcher, battery alerts and command line. The application loads the catalogs from the executable. It needs no translation service.

1. Copy `en.json` to a new file named after a two-letter lowercase language code, such as `pt.json`.
2. Set `name` to the native language name. Use `aliases` for alternative language codes only. Regional variants such as `pt_BR.UTF-8` already match `pt`.
3. Translate each string in `messages`. Keep the keys and placeholders such as `{level}` unchanged. Use plain text. Separate desktop keywords with semicolons and keep the final semicolon.
4. From the `linux` directory, run `cargo test --locked --all-targets`, `node tests/catalogs.cjs` and `node tests/ui.cjs`. The last test needs Playwright Core and a Chromium browser. See the [test instructions](../README.md#verifiche).

The build discovers new catalogs automatically and checks the keys, aliases and placeholders against English. The language selector displays the native names. The launcher generator uses the same files.

**System** checks the first nonempty value of `LC_ALL`, `LANGUAGE`, `LC_MESSAGES` and `LANG`, in that order. In a colon-separated list it picks the first available language. C, POSIX and unmatched locales use English. The aliases `no` and `nn` use the Bokmål catalog.

Use stable message keys for new controls and errors. Keep protocol values, preset identifiers, user-defined profile names and JSON field names independent of the display language.
