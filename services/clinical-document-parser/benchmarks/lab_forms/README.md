# Laboratory forms

Measures how many values of a laboratory sheet are proposed rightly, on 48 synthetic
forms with their truth. Every form has a layout of its own; no real document is used.

```sh
python -m benchmarks.lab_forms.forms OUT --fonts FONT_DIR
# inside the reader's image, so that the recognition is the one of production
PARSER_TABLE_READER=shadow PARSER_OCR_ENGINE=paddle python -m benchmarks.lab_forms.recognize OUT --part 0 --parts 4
python -m benchmarks.lab_forms.score OUT --reader today|table|both
```

A value is right only if name, number, unit, norm and date all are. Forms whose number
divides by three are held out: look at their total only, and never tune to them.

`forms --russian` draws a second series of 24 Russian forms.

2026-12-30, held out:

| Series | Reader | Right | Lost | Wrong and ticked |
| --- | --- | --- | --- | --- |
| 446 values, mostly German | rules alone (2026-12-29) | 14.6 % | 68.2 % | 85 |
| 446 values, mostly German | both | 98.9 % | 0.2 % | 0 |
| 199 values, Russian | both | 93.0 % | 5.5 % | 2 |

What moved the numbers: a flat page is read as it lies (flattening shifted names by a
row), shaded rows get an even background, and a second model spells Cyrillic.
