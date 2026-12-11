description: Write a novel or other long work in Limoniter: a folder of chapters, the corkboard and outline, characters and places, word-count goals, distraction-free writing, readability and the name maker.

# Writing a novel or other long work

Limoniter keeps a long piece of writing as a folder of plain Markdown chapters, which any other editor can open, and gives you the tools a novelist wants beside it: an outline and a corkboard, notes on your characters and places, word-count goals, a quiet screen to write on, and help with names. This page shows you how.

## A novel as a folder of chapters

A manuscript is an ordinary folder. Each chapter is a Markdown file, and a small file called `manuscript.json` keeps their order.

1. Choose **File › New as › Manuscript (novel)…**, give it a title and choose where to keep it.
2. Limoniter makes the folder with a first chapter in `Chapters`, and empty `Characters` and `Places` folders for your notes.
3. The **Manuscript** panel opens beside your files. It lists the chapters in order, each with its words.

In the panel, **+** adds a chapter, and dragging a row moves it. Right-click a chapter to open it, rename it, move it up or down, or put it in the Bin. A chapter's title is its first `# ` heading.

A folder you already have works the same way once it holds a `manuscript.json`. Chapters that are in the folder but not in the order are listed under **Not in the order**, with **+** to add each, or **Add all**, so none is ever lost.

Inside a chapter, a line of three or more asterisks (`* * *`), or a `#` on its own, starts a new scene. A `## ` heading starts one too, and names it.

> Everything is plain text. If you stop using Limoniter, your chapters are still ordinary Markdown files, in order by name.

## The outline and the corkboard

Each scene can carry notes that don't print, written as comments on the lines right after its break:

```
* * *
<!-- synopsis: Mara finds the letter. -->
<!-- status: first draft -->
<!-- label: blue -->
```

- A **synopsis** is a line about what happens, and **note** is anything you want to remember.
- **Status** is one of *to do*, *first draft*, *revised* and *done*, and **label** one of red, orange, yellow, green, blue and purple, to sort scenes any way you like.

Two views show them all at once:

- **View › Writing › Corkboard** ([[Ctrl+K]] [[B]]) lays the scenes out as index cards, each with its title, synopsis, status colour and words. Drag a card to move that scene's text, within a chapter or into another.
- **View › Writing › Outline of scenes** ([[Ctrl+K]] [[L]]) lists chapter, scene and synopsis in rows, and you change a synopsis, status or label in place.

Click a card or a row to go to the scene. Right-click it to set its status and label. Choose the whole book, or just one chapter.

## Characters and places

In the Manuscript panel, **New character…** and **New place…** make a short note in `Characters` or `Places`, with a start for a name, a role (or kind, for a place), a description and where it first appears. They're Markdown files like the chapters, so write as much as you want.

## Goals

Open **Goals** in the Manuscript panel to set:

- the number of words you want in the draft, and the date it's due;
- the words you want to write each day.

With a draft goal and a date, Limoniter says how many words a day finish it on time. The panel shows bars for today and for the draft, and the days of the last month. While you work on a chapter, the status bar says, for example, `1,240 of 2,000 today, 48,300 of 90,000`. What counts as a word leaves out headings, scene breaks, comments, links' addresses and code.

## Writing without distractions

**View › Writing › Distraction-free writing** ([[Ctrl+K]] [[Z]]) hides the menus, panels and bars, and puts your text in a quiet column on the theme's page. The line you're on stays in the middle of the screen, as it does on a typewriter. Move the mouse and a strip at the foot shows the word count and a button to leave; so does [[Esc]].

From **View › Writing** you can turn the typewriter scrolling on for ordinary editing too, keep the line a third of the way down instead of the middle, and choose whether the paragraph or the sentence you're on stays bright while the rest fades.

## Readability

**Tools › Writing › Words › Readability…** measures the file, or just what's selected: how easy it is to read (the Flesch reading ease and the school grade it suits), the words, sentences and paragraphs, how long it takes to read, and the longest and hardest sentences, each a click from its place. It's for English.

**Tools › Writing › Words › Mark very hard sentences** underlines them as you write, if you'd like to be told.

## The name maker

**Tools › Writing › Words › Name maker…** thinks of names for characters.

- **First names**, **Surnames** and **Full names** come from real lists of names people were given, so they sound like people. Choose men, women or anyone, the decade of birth, and how rare a name can be. Full names are US names; first names can also be of England and Wales, France, Ireland and Norway, which you choose under **Country**.
- **Invented names** make up names that were nobody's: soft, harsh, elvish-sounding, stony, science fiction, or like real surnames, with a family name too if you'd like one.

**Make more** gives a new list. **Copy** and **Insert** take a name, or **Copy all** and **Insert all** the whole list, to the clipboard or into your text at the cursor.

## Screenplays

A film or a play is written in Fountain, a plain-text format: **File › New as › Screenplay (Fountain)** starts one. **Tools › Writing › Screenplay** lists its scenes and characters (cut down to the scenes one character is in, if you choose), and **View › Show as › Preview** shows it as industry-standard pages, which can be printed or saved as a PDF or a Final Draft file. **Tools › Writing › Screenplay › Lock the script** fixes the scene and page numbers, so new scenes become 12A and nothing is renumbered, and **Issue a revision…** marks what changed since with the revision's colour, the date and a `*` in the margin.
