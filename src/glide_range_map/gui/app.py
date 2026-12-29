"""Serve the page to this computer only, and open it in the browser."""

from contextlib import suppress

from nicegui import ui

from .page import page

PORT = 8643


def start() -> None:
    # Files stay on this computer, so no other device may open the page.
    # Ctrl+C is the way to stop it.
    with suppress(KeyboardInterrupt):
        ui.run(page, title="Glide range map", favicon="🛩️", reload=False, host="127.0.0.1", port=PORT)
