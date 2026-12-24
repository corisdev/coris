# Contract: actions, keys and texts

## On a diagram in a message, a plan or a preview

| Button, in this order | Does | Where |
|---|---|---|
| Show Source | The code block, with **Show Diagram** under it | All |
| Copy Source | The text without its fences on the clipboard | All |
| Open in Tab | US3; a double click does the same | All |

They show under the pointer or when the diagram or one of them has the focus. A diagram is one stop of Tab; its buttons are
the next three. Enter on the diagram opens the tab. While User Story 3 is not built, Open in Tab and Enter are left out.

## Under a source that is not drawn

| When | Text | Button |
|---|---|---|
| A mistake | This diagram could not be drawn: line `<n>`, `<reason>` | Ask the agent to fix it, in the agent's own messages only: not in a sub-agent's answer, an earlier attempt, a plan or a preview |
| A kind not supported | Coris does not draw `<kind>` diagrams yet | none |
| Past a limit | This diagram is too large to draw | none |
| Still arriving, being drawn, or empty | none | none |

"Ask the agent to fix it" adds this to the message box, after what is there, and sends nothing:

````text
This Mermaid diagram could not be drawn: line 3, <reason>. Please fix it.

```mermaid
<source>
```
````

## The tab

| Part | Is |
|---|---|
| Name | The title, else the kind |
| Buttons | Save as SVG…, Copy as Image, Show Source |
| Status bar | The kind and the zoom; the zoom opens the menu of `050` US2.5 |
| Zoom | Click, Alt click, Ctrl or Cmd scroll, pinch, Fit: as `050` US2 |
| Save as SVG… | The system's dialog, named `<name>.svg`. An error shows as a message |
| Copy as Image | A PNG at twice the size, at most 8,192 px on its long side |

## `.mmd` and `.mermaid` files

They open as text. "Open Preview" and Ctrl Shift V (Cmd Shift V) show the diagram alone, with the zoom of the image view,
drawn from the text in the tab. The setting `editor.markdown_preview` does not open them drawn (US2.3).

## Screen readers

A diagram has the role of an image and the name "`<kind>`: `<title>`", or the kind alone. Show Source is how its text is
reached; the source is then a code block like any other.
