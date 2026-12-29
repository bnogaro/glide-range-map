"""Messages for the user that can still be translated after they are written."""

from typing import Self


class Message(str):
    """English text that remembers its template and values, so that the interface can say it in another language."""

    __slots__ = ("template", "values")

    template: str
    values: dict[str, object]

    def __new__(cls, template: str, **values: object) -> Self:
        message = super().__new__(cls, template.format(**values))
        message.template = template
        message.values = values
        return message
