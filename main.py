"""8×8 方塊消除視覺指引助手程式進入點。"""

from __future__ import annotations

from src.capture.screen_capture import enable_dpi_awareness
from src.ui.main_window import AssistantMainWindow


def main() -> None:
    enable_dpi_awareness()
    app = AssistantMainWindow()
    app.run()


if __name__ == "__main__":
    main()
