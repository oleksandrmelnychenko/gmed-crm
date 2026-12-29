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

2026-12-29, held out (446 values):

| Reader | Right | Lost | Wrong and ticked |
| --- | --- | --- | --- |
| today | 14.6 % | 68.2 % | 85 |
| both | 93.5 % | 3.8 % | 4 |

Sheets printed wholly in Cyrillic, units included, are the weak spot (a third to three
quarters right, hardly anything wrong and ticked): the recognition model of the first
engine knows Latin letters only.
