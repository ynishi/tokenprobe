# Fixtures for the price table reader and `report --prices`

These files were made here, by hand. They are price tables in the form the
user writes (see the module doc of `infra::prices`), and every name and number in
them is made up: the model names are the ones the transcript fixtures under
`../claude_code/` carry (`model-a`) or are plainly examples
(`example-model-small`), and no price is the price of any provider's model. They
are small whole numbers and halves, chosen so that a cost can be worked out by
hand. None is a statement of what anything costs.

| File | What it shows |
|------|---------------|
| `example-2026-12.json` | The table the tests of `report --prices` use. `model-a` has two periods that meet at `2026-12-02T04:00:03Z`: the first prices the kinds of token (input, output, cache read, cache write of 5 minutes and of 1 hour, in that order) at 1, 2, 0.5, 3 and 5 per million, the second at twice those. Both price a cache write by lifetime, because the two lifetimes cost differently. It also has two periods of `example-model-small`, which no fixture call uses. |
| `example-other-models.json` | A valid table with no entry for `model-a`: every call of the transcript fixtures is unpriced because its model is not in the table. |
| `example-ended.json` | A valid table whose only entry for `model-a` ends on `2026-12-01`, before the calls of the transcript fixtures: every call is unpriced because no period holds its time. |

The tests build the tables they need to refuse (a price written as a number, an
unknown member, a time that is not in UTC) from the example in the module doc of
`infra::prices`, by changing one thing, so that what a case shows is the one
change.

## Worked costs

With `example-2026-12.json`, in millionths of the currency (a price per million
tokens is a number of millionths per token), over the transcript fixture
`nested`:

| Call | Time | Period | Tokens (in, out, read, write: 5 min + 1 h) | Cost |
|------|------|--------|--------------------------------------------|------|
| main | `04:00:01` | first | 1, 2, 3, 4: 2 + 2 | 1 + 4 + 1.5 + 6 + 10 = 22.5 |
| first agent, first | `04:00:03` | second, which includes its first moment | 10, 20, 30, 40: 15 + 25 | 20 + 80 + 30 + 90 + 250 = 470 |
| first agent, second | `04:00:04` | second | 100, 200, 300, 400: 150 + 250 | 200 + 800 + 300 + 900 + 2500 = 4700 |
| second agent | `04:00:06` | second | 1000, 2000, 3000, 4000: 1500 + 2500 | 2000 + 8000 + 3000 + 9000 + 25000 = 47000 |

so the main run costs `0.0000225`, the first agent `0.00517`, the second agent
`0.047`, and the report `0.0521925`.

Over the transcript fixture `split`, whose three calls are all in the second
period or have no time: the first call (1, 2, 3, 40: 15 + 25) costs
2 + 8 + 3 + 90 + 250 = 353 millionths, `0.000353`; the second has cache writes
and no split, so it is unpriced for that reason; the third has no time, so it is
unpriced for that.
