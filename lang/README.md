# Limoniter's languages

One file for each language (`de.tsv`, `fr.tsv`…): the English, a tab, and the translation, a line each. They aren't in
the program. limoniter.com has them, and Limoniter fetches the one chosen in Settings, Appearance, and any newer one
within a day. So they're changed, and languages added, without building or releasing Limoniter.

- `\n` is a new line, `\t` a tab and `\\` a backslash. What's in braces (`{name}`, `{}`, `{:04X}`) stays as it is, and
  unnamed `{}` stay in their order. English a file doesn't have is shown in English.
- `languages.txt` is the list: a code, a tab, and the language's own name for itself. A language isn't offered until
  it's there.
- `catalogue.txt` is all the English there is, written from the program's source by
  `cargo test --release -- --ignored write_the_catalogue`.

        python3 web/tools/make-lang.py check               # every file, as the website's workflow does first
        python3 web/tools/make-lang.py missing FOLDER      # the English each language hasn't got, in FOLDER/CODE.txt

To see a file in Limoniter before it's published, start Limoniter with `LIMONITER_LANG_FOLDER` naming this folder.
Pushing a change here to `main` publishes it, with the website.
