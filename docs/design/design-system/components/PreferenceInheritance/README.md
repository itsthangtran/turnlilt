# PreferenceInheritance

How a Folder inherits the user’s personal speaking preferences and overrides some of them, and how hotwords combine from Space and Folder. Native pop-ups, text areas and token fields only.

## Speaking preferences
Personal settings are the default for every meeting: **Speaking Style** (Simple & Natural, Professional, Casual), **Response Language**, **Response Length**, and optional additional speaking instructions.

A Folder may override each preference on its own:
- **Inherited:** the pop-up’s first item, checked: “Personal Setting (Simple & Natural)”. A separator, then the explicit choices.
- **Overridden:** the pop-up shows the Folder’s value; a caption in `app-caption`, `text-tertiary`: “This Folder · Personal: Standard”.
- **Instructions:** Folder instructions are added to the personal ones, captioned “This Folder · added to your personal instructions”.
- **Restore Personal Settings:** one button under the group, shown only when something is overridden; it returns every value to inherited.
- No Space-level speaking style. Speaking preferences are kept apart from Folder context (what the project is about), in a different section.

## Hotwords
- **Space hotwords:** a token field, shared by every Folder in the Space.
- **Folder hotwords:** a token field for this Folder only.
- Return or comma adds a token; a token may contain spaces (“Lena Park”, “idempotency key”); Delete removes the selected token.
- **In use here:** a read-only disclosure listing the effective hotwords with their level (“Folder”, “Space”).
- Duplicates: within one level, a warning (“‘Kafka’ is already a Folder hotword.”) and no second token; across levels, merged, with the Folder’s spelling winning (“replaces Space spelling ‘QA signoff’”).
- Keep common cases simple: no import, categories or separate dictionary window.

## Validation
Participants: whether “Personal Setting (…)” is read as inherited, and whether people find where a word comes from. Native: token field behavior with names containing spaces and diacritics.
