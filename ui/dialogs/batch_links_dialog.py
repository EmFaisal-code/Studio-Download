import re
from pathlib import Path
from PySide6.QtCore import Qt, Signal
from PySide6.QtWidgets import (
    QDialog, QVBoxLayout, QHBoxLayout, QLabel,
    QPushButton, QPlainTextEdit, QFrame, QFileDialog,
    QMessageBox, QApplication, QSizePolicy
)
from backend.i18n import t

class BatchLinksDialog(QDialog):
    """
    Modal dialog allowing users to paste multiple video & playlist URLs (TikTok or YouTube)
    or import a .txt file containing links for unified batch processing.
    """
    links_submitted = Signal(list)

    def __init__(self, initial_text: str = "", parent=None):
        super().__init__(parent)
        self.setWindowTitle("Studio Download // BATCH_MULTI_LINK_INGESTION")
        self.setFixedSize(680, 520)
        self.setModal(True)

        self.setStyleSheet("""
            QDialog {
                background-color: #09090b;
                color: #f4f4f5;
                font-family: 'JetBrains Mono', monospace;
            }
            QFrame#headerFrame {
                background-color: #111216;
                border-bottom: 1px solid #27272a;
            }
            QFrame#footerFrame {
                background-color: #111216;
                border-top: 1px solid #27272a;
            }
            QPlainTextEdit#txtLinks {
                background-color: #111216;
                border: 1px solid #27272a;
                border-radius: 6px;
                padding: 10px;
                color: #f4f4f5;
                font-family: 'JetBrains Mono', monospace;
                font-size: 11.5px;
                line-height: 1.4;
                selection-background-color: #38bdf8;
                selection-color: #09090b;
            }
            QPlainTextEdit#txtLinks:focus {
                border-color: #38bdf8;
            }
            QPushButton.btnPrimary {
                background-color: #38bdf8;
                color: #09090b;
                border: 1px solid #38bdf8;
                border-radius: 6px;
                padding: 8px 18px;
                font-family: 'JetBrains Mono', monospace;
                font-size: 11.5px;
                font-weight: 800;
            }
            QPushButton.btnPrimary:hover {
                background-color: #7dd3fc;
                border-color: #7dd3fc;
            }
            QPushButton.btnPrimary:disabled {
                background-color: #27272a;
                border-color: #27272a;
                color: #71717a;
            }
            QPushButton.btnSecondary {
                background-color: transparent;
                border: 1px solid #27272a;
                border-radius: 6px;
                padding: 8px 16px;
                color: #a1a1aa;
                font-family: 'JetBrains Mono', monospace;
                font-size: 11px;
                font-weight: 700;
            }
            QPushButton.btnSecondary:hover {
                background-color: #16171d;
                border-color: #38bdf8;
                color: #f4f4f5;
            }
            QPushButton.btnAction {
                background-color: #16171d;
                border: 1px solid #27272a;
                border-radius: 5px;
                padding: 6px 12px;
                color: #38bdf8;
                font-family: 'JetBrains Mono', monospace;
                font-size: 10.5px;
                font-weight: 700;
            }
            QPushButton.btnAction:hover {
                background-color: #1f2029;
                border-color: #38bdf8;
            }
        """)

        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(0)

        # --- 1. HEADER ---
        header = QFrame(self)
        header.setObjectName("headerFrame")
        h_layout = QHBoxLayout(header)
        h_layout.setContentsMargins(20, 16, 20, 16)

        v_head = QVBoxLayout()
        v_head.setSpacing(3)
        lbl_eyebrow = QLabel("// BATCH_INGESTION // MULTI-LINK & PLAYLIST IMPORTER", self)
        lbl_eyebrow.setStyleSheet("color: #38bdf8; font-family: 'JetBrains Mono', monospace; font-size: 10px; font-weight: 700;")
        v_head.addWidget(lbl_eyebrow)

        lbl_head = QLabel(t("batch_links_title"), self)
        lbl_head.setStyleSheet("color: #f4f4f5; font-family: 'JetBrains Mono', monospace; font-size: 14px; font-weight: 800;")
        v_head.addWidget(lbl_head)
        h_layout.addLayout(v_head, 1)

        self.lbl_count_badge = QLabel("[ 0 TAUTAN ]", self)
        self.lbl_count_badge.setStyleSheet("color: #a1a1aa; background-color: #1c1d24; border: 1px solid #27272a; border-radius: 4px; padding: 4px 10px; font-family: 'JetBrains Mono', monospace; font-size: 11px; font-weight: 700;")
        h_layout.addWidget(self.lbl_count_badge, 0, Qt.AlignVCenter)

        layout.addWidget(header)

        # --- 2. BODY CONTENT ---
        body = QFrame(self)
        b_layout = QVBoxLayout(body)
        b_layout.setContentsMargins(20, 16, 20, 16)
        b_layout.setSpacing(10)

        lbl_desc = QLabel(t("batch_links_desc"), self)
        lbl_desc.setStyleSheet("color: #a1a1aa; font-family: 'JetBrains Mono', monospace; font-size: 11px; line-height: 1.4;")
        lbl_desc.setWordWrap(True)
        b_layout.addWidget(lbl_desc)

        # Text input area
        self.txt_links = QPlainTextEdit(self)
        self.txt_links.setObjectName("txtLinks")
        self.txt_links.setPlaceholderText(
            "Tempelkan daftar URL video atau playlist di sini (satu URL per baris)...\n\n"
            "Mendukung:\n"
            "• TikTok Video (https://www.tiktok.com/@user/video/1234567890)\n"
            "• TikTok Playlist/Collection (https://www.tiktok.com/@user/playlist/Title-123456)\n"
            "• TikTok Shortlink (https://vt.tiktok.com/ZS...)\n"
            "• YouTube Video & Playlist (https://www.youtube.com/watch?v=... / playlist?list=...)"
        )
        self.txt_links.textChanged.connect(self._on_text_changed)
        b_layout.addWidget(self.txt_links, 1)

        # Action Toolbar (Import .txt, Paste, Clear)
        toolbar = QHBoxLayout()
        toolbar.setSpacing(8)

        btn_import = QPushButton(t("batch_links_import_btn"), self)
        btn_import.setProperty("class", "btnAction")
        btn_import.setCursor(Qt.PointingHandCursor)
        btn_import.clicked.connect(self._import_txt_file)
        toolbar.addWidget(btn_import)

        btn_paste = QPushButton(t("batch_links_paste_btn"), self)
        btn_paste.setProperty("class", "btnAction")
        btn_paste.setCursor(Qt.PointingHandCursor)
        btn_paste.clicked.connect(self._paste_from_clipboard)
        toolbar.addWidget(btn_paste)

        btn_clear = QPushButton(t("batch_links_clear_btn"), self)
        btn_clear.setProperty("class", "btnAction")
        btn_clear.setCursor(Qt.PointingHandCursor)
        btn_clear.clicked.connect(lambda: self.txt_links.clear())
        toolbar.addWidget(btn_clear)

        toolbar.addStretch()

        self.lbl_stats = QLabel("// Menunggu input tautan...", self)
        self.lbl_stats.setStyleSheet("color: #71717a; font-family: 'JetBrains Mono', monospace; font-size: 10.5px;")
        toolbar.addWidget(self.lbl_stats)

        b_layout.addLayout(toolbar)
        layout.addWidget(body, 1)

        # --- 3. FOOTER ---
        footer = QFrame(self)
        footer.setObjectName("footerFrame")
        f_layout = QHBoxLayout(footer)
        f_layout.setContentsMargins(20, 12, 20, 12)

        f_layout.addStretch()

        btn_cancel = QPushButton(t("playlist_btn_close"), self)
        btn_cancel.setProperty("class", "btnSecondary")
        btn_cancel.setCursor(Qt.PointingHandCursor)
        btn_cancel.clicked.connect(self.reject)
        f_layout.addWidget(btn_cancel)

        self.btn_submit = QPushButton(t("batch_links_process_btn").format(count=0), self)
        self.btn_submit.setProperty("class", "btnPrimary")
        self.btn_submit.setCursor(Qt.PointingHandCursor)
        self.btn_submit.setEnabled(False)
        self.btn_submit.clicked.connect(self._submit_links)
        f_layout.addWidget(self.btn_submit)

        layout.addWidget(footer)

        if initial_text:
            self.txt_links.setPlainText(initial_text.strip())

    def _extract_valid_urls(self) -> list[str]:
        raw_text = self.txt_links.toPlainText()
        # Find all http/https links
        raw_matches = re.findall(r'(https?://[^\s<>"\']+)', raw_text)
        valid_urls = []
        seen = set()
        for u in raw_matches:
            clean = u.strip().rstrip(".,;)>]")
            if clean and clean not in seen:
                seen.add(clean)
                valid_urls.append(clean)
        return valid_urls

    def _on_text_changed(self):
        urls = self._extract_valid_urls()
        count = len(urls)

        tt_count = sum(1 for u in urls if any(k in u.lower() for k in ("tiktok.com", "vt.tiktok.com", "vm.tiktok.com")))
        yt_count = sum(1 for u in urls if any(k in u.lower() for k in ("youtube.com", "youtu.be")))
        other_count = count - (tt_count + yt_count)

        if count > 0:
            self.lbl_count_badge.setText(f"[ {count} TAUTAN ]")
            self.lbl_count_badge.setStyleSheet("color: #38bdf8; background-color: #0c2134; border: 1px solid #0284c7; border-radius: 4px; padding: 4px 10px; font-family: 'JetBrains Mono', monospace; font-size: 11px; font-weight: 700;")
            
            parts = []
            if tt_count > 0:
                parts.append(f"{tt_count} TikTok")
            if yt_count > 0:
                parts.append(f"{yt_count} YouTube")
            if other_count > 0:
                parts.append(f"{other_count} Web/Stream")
            stats_str = ", ".join(parts) if parts else "0"
            self.lbl_stats.setText(f"// Terdeteksi: {stats_str}")
            self.lbl_stats.setStyleSheet("color: #10b981; font-family: 'JetBrains Mono', monospace; font-size: 10.5px;")
            self.btn_submit.setEnabled(True)
            self.btn_submit.setText(t("batch_links_process_btn").format(count=count))
        else:
            self.lbl_count_badge.setText("[ 0 TAUTAN ]")
            self.lbl_count_badge.setStyleSheet("color: #71717a; background-color: #1c1d24; border: 1px solid #27272a; border-radius: 4px; padding: 4px 10px; font-family: 'JetBrains Mono', monospace; font-size: 11px; font-weight: 700;")
            self.lbl_stats.setText("// Menunggu input tautan...")
            self.lbl_stats.setStyleSheet("color: #71717a; font-family: 'JetBrains Mono', monospace; font-size: 10.5px;")
            self.btn_submit.setEnabled(False)
            self.btn_submit.setText(t("batch_links_process_btn").format(count=0))

    def _paste_from_clipboard(self):
        clip = QApplication.clipboard().text()
        if clip:
            cur = self.txt_links.toPlainText()
            new_text = f"{cur}\n{clip}".strip() if cur.strip() else clip.strip()
            self.txt_links.setPlainText(new_text)

    def _import_txt_file(self):
        path, _ = QFileDialog.getOpenFileName(
            self,
            "Pilih File Daftar Tautan (.txt)",
            "",
            "Text Files (*.txt);;All Files (*)"
        )
        if not path:
            return
        try:
            with open(path, "r", encoding="utf-8", errors="ignore") as f:
                content = f.read()
            cur = self.txt_links.toPlainText()
            new_text = f"{cur}\n{content}".strip() if cur.strip() else content.strip()
            self.txt_links.setPlainText(new_text)
        except Exception as e:
            QMessageBox.critical(self, "Gagal Membaca File", f"Terjadi kesalahan saat membaca file:\n{e}")

    def _submit_links(self):
        urls = self._extract_valid_urls()
        if not urls:
            QMessageBox.warning(self, t("dialog_warning"), t("batch_links_no_valid"))
            return
        self.links_submitted.emit(urls)
        self.accept()

