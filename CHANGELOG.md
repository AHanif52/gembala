# Changelog

`scripts/rilis.sh` puts the section of the version being released on its GitHub release page.

## 0.1.24

### English

- Claude Code follows the pane: switch a pane between light and dark and Claude Code's own colours switch with it.
- Fixed: clicking Deny on the macOS password dialog for a paired machine could unpair it. The machine now rests as "locked", says why, and connects again once you allow it. The dialog is no longer raised again on every retry.

### Indonesia

- Claude Code ngikutin pane: ganti pane ke terang atau gelap, warna Claude Code ikut ganti.
- Diperbaiki: klik Deny di dialog password macOS buat mesin yang udah dipasangkan bisa bikin pasangannya putus. Sekarang mesinnya berstatus "terkunci", ngasih tau sebabnya, dan nyambung lagi begitu lu izinin. Dialognya juga nggak muncul lagi tiap nyoba ulang.

## 0.1.23

### English

- "Review" in the sidebar: finished work of every agent waits in one place. Read the changes, tick files, click a line to leave the agent a note, and commit. Nothing is committed without your click.
- Two agents changing the same file: the sidebar and the pane head say so, with the lines both changed and a message you can send to both.
- Open ports: see which pane holds a port, open it in the browser, copy its address, or stop the program.
- An agent in a new worktree: Gembala shows which files the folder lacks, such as `.env`, copies the ones you pick, and starts the agent once it is ready.
- Codex and Gemini turns have restore points too.
- A small window shows one pane at a time, with the other names above it. Widen it and your layout is back.
- A palette search with no match offers to make it a new task or to search the pane's screen.
- Settings > Tailscale warns before a device's key runs out.
- Settings > Gembala Mobile: choose per phone whether it may answer or only look, remove every phone at once, and see how many agents phones opened (at most four). A phone not seen for 90 days is removed; you can change that or turn it off.
- Fixed: a folder could be shown as "not a repo" while Git was only slow to answer.
- Gembala Mobile, computer side: takes photos sent from the phone (kept at most 24 hours), and shows what you type on the computer in the phone's chat.
- Settings > Gembala Mobile shows a code to download the phone app once a release has one.
- Fixed: a message that got stuck before it was sent could be missing from "Needs you".
- Fixed: the first-run screen showed in the wrong font.
- The phone app itself is not part of this release.

### Indonesia

- "Cek hasil" di sidebar: kerjaan semua agent yang selesai ngumpul di satu tempat. Lihat perubahannya, centang file, klik barisnya buat ninggalin catatan ke agent, lalu commit. Nggak ada yang di-commit tanpa lu klik.
- Dua agent ngubah file yang sama: sidebar dan kepala pane ngasih tau, lengkap sama baris yang diubah dua-duanya dan pesan yang bisa dikirim ke dua-duanya.
- Port yang kebuka: lihat pane mana yang megang port, buka di browser, salin alamatnya, atau berhentiin programnya.
- Agent di worktree baru: Gembala nunjukin file yang belum ada di foldernya, misalnya `.env`, nyalin yang lu pilih, lalu mulai agent-nya kalau udah siap.
- Giliran Codex dan Gemini sekarang punya titik balik juga.
- Jendela kecil nampilin satu pane, nama pane lain ada di atasnya. Lebarin lagi, susunannya balik.
- Pencarian cepat yang hasilnya kosong nawarin jadi tugas baru atau cari di layar pane.
- Pengaturan > Tailscale ngingetin sebelum kunci perangkat habis.
- Pengaturan > Gembala Mobile: atur per HP boleh jawab atau cuma lihat, cabut semua HP sekaligus, dan lihat berapa agent yang dibuka dari HP (paling banyak empat). HP yang 90 hari nggak keliatan dicabut; batasnya bisa diubah atau dimatiin.
- Dibenerin: folder bisa dibilang "bukan repo" padahal Git-nya cuma lama jawab.
- Gembala Mobile, sisi komputer: bisa nerima foto dari HP (disimpan paling lama 24 jam), dan yang lu ketik di komputer ikut muncul di obrolan HP.
- Pengaturan > Gembala Mobile nampilin kode buat unduh app HP begitu ada rilis yang punya app-nya.
- Dibenerin: pesan yang macet sebelum terkirim bisa nggak muncul di "Butuh lu".
- Dibenerin: layar pertama tampil pakai huruf yang salah.
- App HP-nya sendiri belum ikut di rilis ini.

## 0.1.22

### English

- Fixed: certain malformed terminal output could stop Gembala together with every pane. Please update this app and the machines it connects to.
- Settings > General: "Mac stays awake while an agent works", off by default. It lets go 10 minutes after the last agent goes quiet, and on battery the Mac sleeps as usual unless you allow it.
- Settings > Processes: panes go by their tab title, the total reads in GB next to what the Mac has in use, and pointing at the memory bar shows a pane's memory and CPU.
- Settings > Gembala Mobile: a phone paired with one machine can be added to your other machines without another scan.
- On a machine, `gembala tutup-hp` shuts its phone door at once. It opens again only from the app.
- On a machine, `gembala pairs reset` forgets every Mac and phone when the only trusted Mac is gone. It asks for the machine's name first, and its panes stop.
- Gembala Mobile, computer side: notices on Android without Telegram, the folder of a new chat, and who holds the memory when a machine is full. The phone app itself is not part of this release.

### Indonesia

- Dibenerin: keluaran terminal tertentu yang rusak bisa ngeberhentiin Gembala bareng semua pane. Tolong update app ini dan mesin yang disambungin.
- Pengaturan > Umum: "Mac tetap bangun selama ada agent kerja", bawaannya mati. Dilepas 10 menit sesudah agent terakhir diam, dan kalau pakai baterai Mac tetap tidur seperti biasa kecuali lu izinin.
- Pengaturan > Proses: pane disebut pakai judul tabnya, totalnya dalam GB di samping yang kepakai di Mac, dan arahin kursor ke batang memori buat lihat RAM dan CPU satu pane.
- Pengaturan > Gembala Mobile: HP yang udah disandingkan ke satu mesin bisa ditambahin ke mesin lain tanpa scan lagi.
- Di mesin, `gembala tutup-hp` langsung nutup pintu HP-nya. Dibuka lagi cuma dari app.
- Di mesin, `gembala pairs reset` ngelupain semua Mac dan HP kalau satu-satunya Mac yang dipercaya hilang. Nama mesinnya diminta dulu, dan pane di sana berhenti.
- Gembala Mobile, sisi komputer: kabar di Android tanpa Telegram, folder obrolan baru, dan siapa yang makan memori waktu mesinnya penuh. App HP-nya sendiri belum ikut di rilis ini.

## 0.1.21

### English

- Sidebar: three sizes (Full, Compact, Folded), a right-click menu on its empty part to choose what it shows, and a "Needs you only" filter.
- Right-click an agent to pin it to the top or mute its notifications in this app.
- Panes are rounded boxes with a two-line head: the agent, its task, and its pane name. With three or more panes the head is one line. The bar at the bottom of a pane no longer runs past its edge.
- Each terminal command is a card. A failed one offers Run again, Edit command, and "Ask <agent> to fix it", which fills that agent's message box without sending.
- An agent that hit its usage limit can hand its work to another agent: "Oper ke agent lain" opens a summary you can edit, and the waiting messages go with it.
- Quitting asks per machine. Only this Mac is checked by default; agents on other machines keep running unless you check them, and Gembala there stays on for your phone and Telegram.
- A machine running a newer Gembala than this app now offers to update the app.
- Settings > Tailscale shows the delay to each device while that page is open.
- Settings > Processes: the memory bar shows the five heaviest panes, the rest as "Others", and Gembala itself, each with its size. Point at a name for its share and CPU; click it to open that pane's row.
- The changes panel works for an agent on another machine: files changed per turn, their diffs, and restore to an earlier point. Commit and opening a file stay on that machine.
- After an update macOS asks for your login password once per machine, where it could ask several times.
- A machine that runs Gembala without the desktop app now gives a paired phone one workspace, so the phone can start an agent there, in `~/gembala`.
- Gembala Mobile: several fixes on the computer side for the phone app. The phone app itself is not part of this release.

### Indonesia

- Sidebar: tiga ukuran (Lengkap, Ringkas, Lipat), menu klik kanan di bagian kosongnya buat milih apa yang ditampilin, dan saringan "Yang butuh lu aja".
- Klik kanan agent buat nyematin ke atas atau ngediemin notifikasinya di app ini.
- Pane jadi kotak bersudut dengan kepala dua baris: agent, tugasnya, dan nama pane. Kalau ada tiga pane atau lebih, kepalanya satu baris. Bar di bawah pane nggak lagi keluar dari tepinya.
- Tiap perintah terminal jadi kartu. Yang gagal punya tombol Ulangi, Ubah perintah, dan "Suruh <agent> benerin", yang ngisi kotak pesan agent itu tanpa langsung ngirim.
- Agent yang kena limit pemakaian bisa ngoper kerjaannya ke agent lain: "Oper ke agent lain" ngebuka ringkasan yang bisa lu ubah, dan pesan yang nunggu ikut dikirim.
- Keluar sekarang nanya per mesin. Bawaannya cuma Mac ini yang dicentang; agent di mesin lain tetap jalan kecuali lu centang, dan Gembala di sana tetap nyala buat HP dan Telegram.
- Mesin yang Gembala-nya lebih baru dari app ini sekarang nawarin update app.
- Pengaturan > Tailscale nampilin jeda ke tiap perangkat selama halaman itu dibuka.
- Pengaturan > Proses: batang memori nampilin lima pane paling berat, sisanya sebagai "Lainnya", dan Gembala sendiri, masing-masing dengan ukurannya. Arahin kursor ke satu nama buat lihat porsi dan CPU-nya; klik buat ngebuka baris pane itu.
- Panel perubahan sekarang jalan buat agent di mesin lain: file yang diubah per giliran, isinya, dan balikin ke titik sebelumnya. Commit dan buka file tetap di mesin itu.
- Habis update, macOS minta password login sekali per mesin, yang tadinya bisa berkali-kali.
- Mesin yang jalanin Gembala tanpa app desktop sekarang ngasih satu workspace ke HP yang udah disandingkan, jadi HP bisa mulai agent di sana, di `~/gembala`.
- Gembala Mobile: beberapa perbaikan di sisi komputer buat app HP. App HP-nya sendiri belum ikut di rilis ini.

## 0.1.20

### English

- Tailscale on a Mac is read correctly: Settings no longer says it is stopped while it is running.
- Add a machine from Tailscale: pick it from the list of your tailnet instead of typing its address. Machines you already added through SSH are left out of the list.
- A new Settings page, Chat and terminal. Gembala Chat is not in this version yet, so its choices are locked.
- The new worktree dialog has a folder button: pick the parent folder, and the path follows the name you type.
- The usage card is no longer wider than the sidebar.
- When checking for installed agents takes too long, Gembala no longer says that none are installed.
- `gembala` commands end quietly when their output is piped into something that stops reading.
- Gembala Mobile: the computer now also sends memory, CPU, disk, uptime and sleeping panes to a paired phone. The phone app itself is not part of this release.

### Indonesia

- Tailscale di Mac sekarang kebaca benar: Pengaturan nggak lagi bilang mati padahal nyala.
- Tambah mesin dari Tailscale: pilih dari daftar tailnet lu, nggak usah ngetik alamatnya. Mesin yang udah lu tambah lewat SSH nggak ditampilin lagi di daftar.
- Halaman baru di Pengaturan, Chat dan terminal. Gembala Chat belum ada di versi ini, jadi pilihannya masih dikunci.
- Dialog worktree baru punya tombol folder: pilih folder induknya, alamatnya ngikutin nama yang lu ketik.
- Kartu kuota nggak lagi lebih lebar dari sidebar.
- Kalau pengecekan agent yang terpasang kelamaan, Gembala nggak lagi bilang nggak ada yang terpasang.
- Perintah `gembala` berhenti tanpa pesan error kalau keluarannya disalurkan ke program yang berhenti membaca.
- Gembala Mobile: komputer sekarang juga ngirim memori, CPU, disk, lama nyala, dan pane yang tidur ke HP yang udah disandingkan. App HP-nya sendiri belum ikut di rilis ini.

## 0.1.19

### English

- A new look: a sidebar with a status head, a box for what needs you, the active tab as a card, and a footer with your allowance. Folded, it becomes a narrow rail with a peek card.
- CPU and memory per machine, workspace and pane; the active card shows the model and how full its context is.
- A warmer light theme and one color set for both themes; main buttons are solid blue.
- Settings in four groups (App, Agent, Connections, System), with a search box and an Advanced page where a section has rare settings. Notifications have their own page; Diagnostics holds the version and a health check.
- An agent profile keeps its rare settings on an Advanced page.
- The @@ list can open a new pane for an agent, and Option+Enter opens the send bar. The folder list has "Choose from Finder…".
- Folder panel on the right: browse the pane's folder, open a file, or send it to the agent. Files that may hold secrets never open.
- Harness: the run is a full page, a stage's box shows the last lines of its pane, a pane held by a stage says so with Take over, and the recipe builder checks a recipe before it runs.
- Gembala Mobile (Android) and Tailscale pages in Settings: pair a phone over your own Tailscale.
- A limit card lists the messages waiting for that pane; removing a worktree shows each file's status.
- Machines: the load card, the Folder panel, a new workspace, the helper link, the memory dialogs and the remove question show the name you gave the machine, not its ssh address. Existing workspaces keep their name.
- Machines: connecting gives up after 15 seconds, and a login or program that never answers is stopped after 30 seconds with what ssh printed as the error.

### Indonesia

- Tampilan baru: sidebar dengan kepala status, kotak buat yang butuh lu, tab aktif sebagai kartu, dan kaki berisi sisa kuota. Kalau dilipat jadi rel sempit dengan kartu intip.
- CPU dan memori per mesin, workspace, dan pane; kartu aktif nampilin model dan seberapa penuh konteksnya.
- Tema terang yang lebih hangat dan satu set warna buat dua tema; tombol utama biru penuh.
- Pengaturan dalam empat grup (App, Agent, Sambungan, Sistem), dengan kotak cari dan halaman Lanjutan buat setelan yang jarang diubah. Kabar punya halaman sendiri; Diagnostik berisi versi dan cek kesehatan.
- Profil agent nyimpen setelan yang jarang diubah di halaman Lanjutan.
- Daftar @@ bisa buka pane baru buat agent, dan Option+Enter buka bar kirim. Daftar folder punya "Pilih dari Finder…".
- Panel Folder di kanan: telusuri folder pane, buka file, atau kirim ke agent. File yang mungkin berisi rahasia nggak pernah dibuka.
- Harness: jalannya resep jadi halaman penuh, kotak tahap nampilin baris terakhir pane-nya, pane yang dipegang tahap bilang begitu dengan tombol Ambil alih, dan builder resep ngecek resep sebelum jalan.
- Halaman Gembala Mobile (Android) dan Tailscale di Pengaturan: sandingkan HP lewat Tailscale lu sendiri.
- Kartu limit nampilin pesan yang nunggu pane itu; hapus worktree nampilin status tiap file.
- Mesin: kartu beban, panel Folder, workspace baru, sambungan helper, dialog memori, dan pertanyaan hapus nampilin nama yang lu kasih ke mesin, bukan alamat ssh-nya. Workspace yang udah ada tetap pakai namanya.
- Mesin: nyambung nyerah setelah 15 detik, dan login atau program yang nggak pernah jawab dihentikan setelah 30 detik dengan keluaran ssh sebagai pesan errornya.

## 0.1.18

### English

- Machines: run agents on a Linux machine (a VPS, for example) and see their panes in the same sidebar as this Mac's. Add one with "Add a machine": pick it from `~/.ssh/config`, and the app installs Gembala there and pairs with it. It connects through your own `ssh`; no extra port is opened on the machine.
- Panes on a machine keep running while the Mac is off or asleep. After a restart or a crash there, its panes are listed as asleep and nothing starts until you press Wake. When memory runs out, an agent is stopped before Gembala itself.
- Put a pane on a machine to sleep to free its memory, and wake it later in the same session. Machines with 2 GB of RAM or less do this by themselves after 5 quiet minutes; you can change it in Settings > Machines.
- A machine's menu lets you log in, rename, update, turn off or remove it. Its settings show RAM and disk, and whether it keeps running after a restart.
- `gembala` typed in an ssh session on a machine can list and open its panes. It is off until you turn it on, and asks for a code the app shows once.
- Each machine can have its own Telegram bot, which sends notices while you are away from the Mac.
- Lighter: less CPU while nothing happens and fewer calls with many panes open. The default scrollback is now 1,000 lines per pane.
- Messages between agents: replies now reach an agent that is busy, wait out a permission dialog, and follow a session that was closed and resumed in another pane. A helper that was closed is reported as closed.
- A pane no longer stays "blocked" after you answer a dialog on screen.
- The side panel refuses more files that may hold secrets, such as `token.json` or `credentials.yaml`.

### Indonesia

- Mesin: jalanin agent di mesin Linux (misalnya VPS) dan lihat pane-nya di sidebar yang sama dengan pane di Mac ini. Tambah lewat "Tambah mesin": pilih dari `~/.ssh/config`, lalu app masang Gembala di sana dan menyandingkannya. Sambungannya lewat `ssh` lu sendiri; nggak ada port tambahan yang dibuka di mesin itu.
- Pane di mesin tetap jalan waktu Mac mati atau tidur. Sesudah mesin itu restart atau crash, pane-nya tampil tidur dan nggak ada yang nyala sampai lu pencet Bangunin. Kalau memorinya habis, agent yang dihentikan duluan, bukan Gembala.
- Pane di mesin bisa ditidurin buat ngosongin memorinya, lalu dibangunin lagi di sesi yang sama. Mesin dengan RAM 2 GB atau kurang melakukannya sendiri setelah 5 menit sepi; bisa diubah di Setelan > Mesin.
- Menu tiap mesin: login, ganti nama, update, matiin, atau hapus. Setelannya menampilkan RAM dan disk, dan apakah mesin itu tetap jalan sesudah restart.
- `gembala` yang diketik di sesi ssh di mesin bisa menampilkan dan membuka pane-nya. Mati sampai lu nyalain, dan minta kode yang ditampilkan app sekali.
- Tiap mesin bisa punya bot Telegram sendiri, yang ngirim kabar waktu lu lagi nggak di depan Mac.
- Lebih ringan: CPU lebih kecil waktu diam dan panggilan lebih sedikit waktu banyak pane terbuka. Riwayat bawaan sekarang 1.000 baris per pane.
- Pesan antar agent: balasan sekarang sampai ke agent yang lagi sibuk, menunggu dialog izin selesai, dan mengikuti sesi yang ditutup lalu dilanjutkan di pane lain. Helper yang ditutup dilaporkan ditutup.
- Pane nggak lagi nyangkut "terblokir" setelah lu jawab dialog di layar.
- Panel samping menolak lebih banyak file yang mungkin berisi rahasia, seperti `token.json` atau `credentials.yaml`.

## 0.1.17

### English

- Code files in the side panel now have syntax colors: keywords, strings, numbers and comments are colored for SQL, JSON, YAML, TOML, shell, Python, JavaScript/TypeScript, Rust, Go, Java, CSS, HTML and XML. A small "Syntax color" chip in the panel bar turns it off and remembers your choice. Very large files (over 512 KB) show as plain text.
- Open With in Finder: `.sql` and the other code file types now actually list Gembala (0.1.16 registered them in a way macOS ignored for most extensions, so only `.txt`, `.json`, `.html` and `.xml` worked).

### Indonesia

- File kode di panel samping sekarang berwarna: kata kunci, string, angka, dan komentar diwarnai untuk SQL, JSON, YAML, TOML, shell, Python, JavaScript/TypeScript, Rust, Go, Java, CSS, HTML, dan XML. Chip kecil "Warna sintaks" di bar panel bisa mematikannya dan pilihanmu diingat. File yang sangat besar (di atas 512 KB) tampil polos.
- Buka dengan di Finder: `.sql` dan jenis file kode lainnya sekarang benar-benar menawarkan Gembala (0.1.16 mendaftarkannya dengan cara yang diabaikan macOS untuk sebagian besar ekstensi, jadi cuma `.txt`, `.json`, `.html`, dan `.xml` yang jalan).

## 0.1.16

### English

- Code and text files open in the side panel: `.sql`, `.txt`, `.log`, `.json`, `.yaml`, `.toml`, `.sh`, `.py`, `.js`, `.ts`, `.rs`, `.go`, `.java`, `.css`, `.html`, `.xml` and a few more show as plain monospace text with line numbers. They are read-only (no editing or saving here), and files like `.env` or keys are never opened. They open the same ways as Markdown: Cmd-click a path in the terminal, the Changes list, or Finder (Open With, or drop on the Dock icon).

### Indonesia

- File kode dan teks bisa dibuka di panel samping: `.sql`, `.txt`, `.log`, `.json`, `.yaml`, `.toml`, `.sh`, `.py`, `.js`, `.ts`, `.rs`, `.go`, `.java`, `.css`, `.html`, `.xml` dan beberapa lainnya tampil sebagai teks monospace polos dengan nomor baris. Cuma bisa dibaca (nggak bisa diubah atau disimpan di sini), dan file seperti `.env` atau kunci nggak pernah dibuka. Cara bukanya sama kayak Markdown: Cmd-klik path di terminal, daftar Perubahan, atau Finder (Buka dengan, atau seret ke ikon Dock).

## 0.1.15

### English

- Markdown panel: saving a long file works again. Files over about 64 KB failed to save (the panel showed "This file couldn't be opened") and your edits stayed unsaved. The limit is now 16 MiB for what the app sends, so any file the panel can open (up to 2 MiB) saves.
- Markdown files open from Finder: `.md` and `.markdown` files can now be opened with Gembala (right-click > Open With, or drop them on the Dock icon) and show up in the Markdown panel. Other files in the same drop are skipped with a short note.

### Indonesia

- Panel Markdown: nyimpen file panjang jalan lagi. File di atas sekitar 64 KB gagal tersimpan (panel menampilkan "This file couldn't be opened") dan perubahan lu nyangkut belum tersimpan. Batasnya sekarang 16 MiB untuk yang dikirim app, jadi file apa pun yang bisa dibuka panel (sampai 2 MiB) bisa disimpan.
- File Markdown dibuka dari Finder: file `.md` dan `.markdown` sekarang bisa dibuka lewat Gembala (klik kanan > Buka dengan, atau seret ke ikon Dock) dan tampil di panel Markdown. File lain di seretan yang sama dilewati dengan catatan singkat.

## 0.1.14

### English

- Sidebar: the small "helper" tag on a helper row now hides when the sidebar is narrow, so it never squeezes the helper's name down to nothing.

### Indonesia

- Sidebar: tag kecil "pembantu" di baris helper sekarang disembunyikan kalau sidebar sempit, jadi nama helper nggak lagi kepotong sampai hilang.

## 0.1.13

### English

- Sidebar: ⌘D on a plain terminal now lists one row per pane (name, status, and the command if one is running) instead of a single row with dots. A helper hangs under the pane that opened it here too. A tab with an agent keeps folding its idle shells into "+N shell".
- A "wants to close <pane>" card no longer stays on screen after you close that pane yourself. The agent that asked now hears `target_gone` instead of waiting forever, and it can take the request back with `gembala cancel <id>` (it used to answer "already sent"). Cards for an "open a pane" request from a pane that closed go away the same way.

### Indonesia

- Sidebar: ⌘D di terminal biasa sekarang satu baris per pane (nama, status, dan perintah yang lagi jalan), bukan satu baris dengan titik. Helper juga menggantung di bawah pane yang membukanya di sini. Tab yang ada agent-nya tetap melipat shell idle jadi "+N shell".
- Kartu "mau nutup <pane>" nggak lagi nyangkut di layar setelah lu nutup pane itu sendiri. Agent yang minta sekarang dapat `target_gone`, bukan nunggu selamanya, dan bisa menarik permintaannya dengan `gembala cancel <id>` (dulu dijawab "sudah terkirim"). Kartu "buka pane" dari pane yang sudah ditutup juga hilang dengan cara yang sama.

## 0.1.12

### English

- Sidebar: in a tab you split by hand, a helper now hangs right under the agent that opened it instead of landing below the "+N shell" line. One blue line runs down the agent and all its helpers so they read as a group. A single helper gets a ↳ arrow and a small "helper" tag; two or more get their own "N helpers" line under the agent. Helpers nobody opened (the harness, or an agent that is gone) follow the pane rows, and "+N shell" is always the last row.

### Indonesia

- Sidebar: di tab yang lu belah manual, helper sekarang menggantung tepat di bawah agent yang membukanya, bukan jatuh di bawah baris "+N shell". Satu garis biru turun di agent dan semua helper-nya supaya terbaca satu kelompok. Satu helper dapat panah ↳ dan tag kecil "pembantu"; dua atau lebih dapat baris "N pembantu" sendiri di bawah agent. Helper tanpa pembuka (dibuka harness, atau agent-nya sudah tidak ada) menyusul sesudah baris pane, dan "+N shell" selalu baris terakhir.

## 0.1.11

### English

- FR-109: a Markdown side panel next to the pane. Read or edit `.md` files with the text and a live preview side by side; open it with ⌘-click on a path in the terminal, from the Changes list or the action palette. Saves are atomic and never overwrite a change made meanwhile without asking (side by side, use the agent's file, or overwrite).
- Antigravity (`agy`, FR-108) and the Gemini CLI (FR-88) join the built-in agents. Command Code (FR-104) shipped in the 0.1.10 notes but its code lands here.
- Typing a bare `cmd`, `agy` or `omp` opens that agent over your shell; when it exits, the same shell comes back with its scrollback. Structured panes for Command Code, Antigravity and Oh My Pi (FR-107, FR-110) are built in.
- Helpers: the "Jejerin" grid shows the owner and up to 3 helpers side by side, draggable; helpers collapse to one line in the sidebar. A tab split by hand lists each of its agents as a row.
- Messages between agents: request/note/result kinds, cancel or edit a queued message, queued messages and cards survive a restart as held cards, a stuck reply gets a "Send now" button (FR-89, FR-90, FR-95, FR-106).
- A task panel beside the message box (FR-92); agents' report drafts are listed with Review/Discard (FR-100).
- An agent that hits a limit holds its queue; choose to send at the reset or try now (FR-93). The Claude allowance now comes from the OAuth usage endpoint, with per-model weeks (FR-102).
- Restore points get a per-profile switch and plain wording (FR-70).
- Simple mode: plain wording across the Changes panel, Settings, Harness flow and New task (FR-99).
- Harness: recipe builder with drag-to-reorder stages and a fallback chain, custom stage from a need, earlier runs listed from disk.
- The UI reconnects with a small notice when the daemon connection drops, and no longer forces a full-page layout on every terminal render.
- Security hardening: the UI socket pins the app's code signature, per-pane output markers use a nonce, `wait --pattern` reads the redacted screen, look-alike origin labels are flagged; CI runs cargo-deny and npm audit.
- Telegram: `//cmd` types `/cmd` into the pane; links in a screen-fallback "done" card stay tappable.

### Indonesia

- FR-109: panel Markdown di samping pane. Baca atau ubah file `.md` dengan teks dan pratinjau langsung berdampingan; buka lewat ⌘-klik path di terminal, dari daftar Perubahan, atau palet aksi. Simpan atomik dan nggak pernah menimpa ubahan yang masuk di tengah jalan tanpa nanya (sandingkan, pakai file agent, atau timpa).
- Antigravity (`agy`, FR-108) dan Gemini CLI (FR-88) jadi agent bawaan. Command Code (FR-104) udah ada di catatan 0.1.10 tapi kodenya baru masuk di sini.
- Ngetik `cmd`, `agy` atau `omp` polos membuka agent itu di atas shell lu; pas keluar, shell yang sama balik lengkap dengan scrollback-nya. Pane terstruktur untuk Command Code, Antigravity dan Oh My Pi (FR-107, FR-110) ikut ada.
- Helper: grid "Jejerin" nampilin pemilik dan maks 3 helper berdampingan, bisa digeser; di sidebar helper diringkas jadi satu baris. Tab yang dibelah manual menulis tiap agent-nya sebagai baris sendiri.
- Pesan antar agent: jenis request/note/result, batalin atau ubah pesan antrean, pesan antre dan kartu selamat dari restart sebagai kartu tertahan, balasan yang nyangkut dapat tombol "Kirim sekarang" (FR-89, FR-90, FR-95, FR-106).
- Panel tugas di samping kotak pesan (FR-92); draf laporan dari agent tampil dengan Tinjau/Buang (FR-100).
- Agent yang kena limit menahan antreannya; lu pilih kirim pas reset atau coba sekarang (FR-93). Jatah Claude sekarang dari endpoint OAuth, lengkap dengan minggu per model (FR-102).
- Titik pulih punya saklar per profil dan kata-kata yang lebih jelas (FR-70).
- Mode Sederhana: bahasa polos di panel Perubahan, Pengaturan, alur Harness dan Tugas baru (FR-99).
- Harness: pembuat resep dengan urutan tahap yang bisa diseret dan rantai cadangan, tahap kustom dari kebutuhan, run sebelumnya dibaca dari disk.
- UI nyambung ulang dengan pemberitahuan kecil kalau koneksi daemon putus, dan nggak lagi memaksa layout seluruh halaman tiap terminal dirender.
- Penguatan keamanan: soket UI mengunci tanda tangan kode app, penanda output per pane pakai nonce, `wait --pattern` membaca layar yang sudah disamarkan, label asal yang menyerupai ditandai; CI menjalankan cargo-deny dan npm audit.
- Telegram: `//cmd` mengetik `/cmd` ke pane; tautan di kartu "selesai" versi layar tetap bisa diketuk.

## 0.1.10

### English

- FR-104: Command Code (1.88+) joins the built-in agents, with session-local status hooks, resume/picker, model/effort, and `cmd`/`cmdc` shell aliases; its gold ⌘ sits in a dashed allowance ring until usage data is available (check `/usage`).
- A helper pane is no longer closed for being idle while a message to it is still waiting for your approval or in its queue (the card used to disappear with it).
- An agent asking to close a helper it opened that is still working or waiting now shows you the close card (with its status) instead of being refused.
- `gembala wait` can wait up to 6 hours (`--timeout 21600`), so a long task given to another agent no longer looks like a failure after an hour.
- A debug or development build of Gembala says "debug · <branch>" at the top of the window, so it can't be mistaken for the installed app.
- Telegram: a Claude question where you can pick several answers now arrives as a poll; voting sends your picks to Claude (the buttons used to tick boxes with no way to submit). Question cards also show the question itself.
- A Claude account added in Settings (`claude-<account>`) now works in shell panes that were already open, from their next prompt.
- Telegram: a "asks for a password" card says to answer it on the Mac (passwords never go through the phone).

### Indonesia

- FR-104: Command Code (1.88+) jadi agent bawaan, lengkap dengan hook status per sesi, lanjut/pilih sesi, model/effort, dan alias shell `cmd`/`cmdc`; ikon ⌘ emas tampil dalam cincin jatah putus-putus selama datanya belum tersedia (cek `/usage`).
- Pane helper nggak lagi ditutup karena nganggur selama masih ada pesan buat dia yang nunggu persetujuan lu atau masih antre (dulu kartunya ikut hilang).
- Agent yang minta nutup helper yang dia buka sendiri tapi masih kerja atau nunggu sekarang nampilin kartu tutup ke lu (lengkap dengan statusnya), bukan ditolak.
- `gembala wait` bisa nunggu sampai 6 jam (`--timeout 21600`), jadi tugas panjang ke agent lain nggak kelihatan gagal setelah sejam.
- Build debug atau development Gembala nulis "debug · <branch>" di atas jendela, jadi nggak ketuker sama app yang terpasang.
- Telegram: pertanyaan Claude yang jawabannya boleh lebih dari satu sekarang datang sebagai poll; vote = jawaban lu kekirim ke Claude (dulu tombolnya cuma nyentang tanpa bisa dikirim). Kartu pertanyaan juga nampilin pertanyaannya.
- Akun Claude yang baru ditambah di Pengaturan (`claude-<akun>`) langsung kepake di pane shell yang udah kebuka, mulai prompt berikutnya.
- Telegram: kartu "minta password" bilang jawabnya di Mac (password nggak pernah lewat HP).

## 0.1.9

### English

- Agents can request a model and effort when asking you to open a new pane. Choose a listed model or enter an ID in the confirmation card; a setting doesn't change an agent pane that's already open.
- The Open and send card lists models from the destination agent and login (Codex, Oh My Pi, OpenCode, Gemini). Claude keeps its latest-model aliases; entering a model ID always works, including when the CLI cannot list models.
- "Needs you" (sidebar): everything that waits for a person in one list, from any agent: a permission, an answer, a password, a folder to trust, a message to approve, an agent to open, or a harness gate. One sentence per row, longest wait on top, grouped by what it blocks; the row takes you to its pane or card. A pane that asks gets a bar above it with the agent's own question and the same buttons as the Telegram card (Claude, Codex, Oh My Pi, OpenCode; an agent whose dialog was never recorded says "Open to answer"). Cards in one pane stack (front card whole, the rest fold with "See"), and the message box is a column that narrows the pane instead of covering the buttons. Settings › General › Notifications turns the bar off; the list, bell and Telegram stay.
- A tab whose pane waits for your OK (a message, an agent to open, a harness gate) says "waiting for your OK" in the sidebar, and ⌘⇧U cycles to it too.
- Fewer approval cards: the harness messages its own stage panes, and an agent messages a helper it opened through a card you approved, without asking again.
- Simple mode names the agent, not shell-N, in the tab, the pane head and the message box.
- A tab split by hand lists each of its agents as its own row in the sidebar.
- After an upgrade, a "What's new" card shows this list once (and names releases you skipped); Esc or a click outside closes it.
- Panes no longer inherit `NO_COLOR` from the agent that started the daemon.
- A pane whose agent exited is a plain shell again: `gembala send` to it is refused instead of typing the message into zsh, and `gembala status` no longer lists it until an agent runs there again.
- Notifications say who needs you and why: the pane and its agent, what it waits for (a permission, an answer, a password, your OK, or a failure) or that it finished, and what to do next. One banner per pane; a banner goes away once you answer, and panes that finish together share one. Each kind has its own switch in Settings › General › Notifications.
- Report a problem (⌘P › Report a problem): Gembala fills in the versions, you check the text, and it opens a new GitHub issue in your browser. Nothing is sent until you press Submit there. Agents can draft one with `gembala report`.
- How much allowance is left per agent login (Claude, Codex, Oh My Pi, Gemini) shows in a rail beside the panes.
- Helper panes an agent opens show as sub-tabs under its tab, with their stage and status.
- The pane bar shrinks with its width; what doesn't fit moves into a "…" menu.
- Lighter: the default scrollback is now 2,000 lines (each line costs memory in every live pane). Already set to more? Settings › Appearance.
- Telegram: permission cards say what the agent asks for and why, with buttons right under the text (Oh My Pi, OpenCode, Claude, Codex). Codex's done card waits for its answer instead of showing its screen. Claude's web-fetch dialog now counts as "needs you".
- Telegram: a "done" card now carries the agent's own answer for Claude, Codex and Oh My Pi (the pane's screen only when the agent has no answer hook). Claude's tool-call rows stay off the phone, and a screen showing a picker or dialog (Claude's `/model`, a permission list) is never sent: the card says the answer wasn't read and points at `/lihat`. A `/` command that isn't the bot's (`/exit`, `/compact`, `/clear`, `/model`) goes to the pane, reply-to-card included.
- Agents can ask to close any pane in their workspace, not only a helper they opened: `gembala close <pane>` waits as a card in the asking pane (close it or leave it) and the asking agent gets the answer through `gembala wait`.
- A dropped connection no longer greys out every pane with "This pane stopped because the daemon stopped or was restarted": Gembala asks the daemon which run it is, and when it is the same one the panes are re-attached where they were, their screen rebuilt from the daemon (no Restart click, so no agent opened twice). The same happens to a pane that fell behind a big burst of output: it is re-attached instead of having its connection cut.
- Telegram: phone text follows the last pane only while an agent still runs in it, so a reply to a card an agent posted through the bot itself (no pane name on its first line) no longer lands on the shell that pane became; a shell pane's refusal now names the pane.
- Fixes: a Claude pane no longer stays on "needs permission" after the prompt is gone; a second click on "Open and send" no longer opens another pane.
- A Claude pane whose session file reads idle no longer stays on "needs permission" when the prompt hook came from a background agent.
- Settings: Esc closes the add-account form without closing Settings; the form stays closed until "+ Add account" is pressed.
- Settings covers the whole window again: the sidebar's resize line no longer cuts through it, and the usage rail dims behind it.
- The bell starts empty after opening the app: a pane that finished while Gembala was closed no longer opens a bell entry or a banner, and a pane on screen in the front window never adds to the badge.
- Oh My Pi starts in auto mode (`--approval-mode=yolo`), from its profile and when typed in a zsh pane; a profile with `permission = "default"` keeps it asking.

### Indonesia

- Agent bisa minta model dan effort waktu minta lu buka pane baru. Pilih model dari daftar atau isi ID-nya sendiri di kartu konfirmasi; pane agent yang udah kebuka nggak ikut berubah.
- Kartu Buka dan kirim sekarang nampilin model dari agent dan login tujuan (Codex, Oh My Pi, OpenCode, Gemini). Claude tetap pakai alias model terbaru; ngetik ID model sendiri selalu bisa, termasuk kalau CLI-nya nggak bisa ngasih daftar.
- "Butuh lu" (sidebar): semua yang nunggu lu ada di satu daftar, dari agent mana pun: izin, jawaban, password, folder yang perlu dipercaya, pesan yang perlu disetujui, agent yang mau dibuka, atau gerbang harness. Satu kalimat per baris, yang paling lama nunggu di atas, dikelompokkan menurut apa yang ketahan; klik barisnya buat langsung ke pane atau kartunya. Pane yang nanya dapat bar di atasnya, isinya pertanyaan agent itu sendiri dan tombol yang sama dengan kartu Telegram (Claude, Codex, Oh My Pi, OpenCode; agent yang dialognya belum pernah direkam bilang "Buka buat jawab"). Kartu di satu pane ditumpuk (kartu depan utuh, sisanya dilipat dengan "Lihat"), dan kotak pesan jadi kolom yang menyempitkan pane, nggak lagi nutupin tombol. Bar bisa dimatikan di Pengaturan › Umum › Notifikasi; daftar, lonceng, dan Telegram tetap jalan.
- Tab yang pane-nya nunggu persetujuan lu (pesan, agent yang mau dibuka, gerbang harness) bilang "nunggu lu setujui" di sidebar, dan ⌘⇧U juga lompat ke situ.
- Kartu persetujuan lebih sedikit: harness kirim pesan ke pane tahapnya sendiri, dan agent kirim pesan ke helper yang dia buka lewat kartu yang udah lu setujui, tanpa nanya lagi.
- Mode Sederhana nyebut nama agent, bukan shell-N, di tab, kepala pane, dan kotak pesan.
- Tab yang lu belah sendiri nampilin tiap agent di dalamnya sebagai baris sendiri di sidebar.
- Habis upgrade, kartu "Yang baru" nampilin daftar ini sekali (plus nyebut rilis yang kelewat); Esc atau klik di luar kartu buat nutup.
- Pane nggak lagi ikut kebawa `NO_COLOR` dari agent yang nyalain daemon.
- Pane yang agent-nya udah keluar balik jadi shell biasa: `gembala send` ke situ ditolak, nggak lagi ngetik pesannya ke zsh, dan `gembala status` nggak nampilin pane itu sampai ada agent jalan lagi di sana.
- Notifikasi sekarang bilang siapa yang butuh lu dan kenapa: pane dan agent-nya, apa yang ditunggu (izin, jawaban, password, persetujuan lu, atau kegagalan), atau bahwa tugasnya selesai, plus apa yang perlu lu lakukan. Satu banner per pane; banner hilang setelah lu menjawab, dan pane yang selesai barengan berbagi satu banner. Tiap jenis punya saklar sendiri di Pengaturan › Umum › Notifikasi.
- Laporkan masalah (⌘P › Laporkan masalah): Gembala isi versi buat lu, lu cek teksnya, lalu Gembala buka issue GitHub baru di browser. Belum ada yang dikirim sampai lu menekan Submit di sana. Agent juga bisa nyiapin laporan lewat `gembala report`.
- Sisa jatah per login agent (Claude, Codex, Oh My Pi, Gemini) sekarang tampil di sisi pane.
- Pane helper yang dibuka agent tampil sebagai sub-tab di bawah tab-nya, lengkap dengan tahap dan status.
- Bar pane menyesuaikan lebar; yang nggak muat pindah ke menu "…".
- Lebih ringan: scrollback bawaan sekarang 2.000 baris (tiap baris memakai memori di setiap pane aktif). Kalau sebelumnya lu sudah mengatur angka lebih besar, pengaturan itu tetap dipakai. Lihat Pengaturan › Tampilan.
- Telegram: kartu izin menjelaskan apa yang diminta agent dan alasannya, dengan tombol tepat di bawah teks (Oh My Pi, OpenCode, Claude, Codex). Kartu selesai Codex menunggu jawaban agent, bukan menampilkan layarnya. Dialog ambil web Claude sekarang dihitung sebagai "butuh lu".
- Telegram: kartu "selesai" sekarang membawa jawaban agent untuk Claude, Codex, dan Oh My Pi (layar pane cuma dipakai kalau agent belum punya hook jawaban). Baris pemanggilan tool Claude tidak dikirim ke ponsel. Layar yang menampilkan pemilih atau dialog (misalnya `/model` Claude atau daftar izin) tidak dikirim; kartu bilang jawabannya belum dibaca dan mengarahkan lu ke `/lihat`. Perintah `/` selain milik bot (`/exit`, `/compact`, `/clear`, `/model`) diteruskan ke pane, termasuk saat membalas kartu.
- Agent sekarang bisa minta pane mana pun di workspace-nya ditutup, bukan cuma helper yang dia buka: permintaannya jadi kartu di pane yang meminta (tutup atau biarkan), lalu jawaban lu dikirim lewat `gembala wait`.
- Koneksi putus tidak lagi membuat semua pane abu-abu dengan pesan "This pane stopped because the daemon stopped or was restarted": Gembala menanyakan daemon mana yang aktif, lalu menyambungkan kembali pane kalau prosesnya sama dan membangun ulang layarnya dari daemon. Lu nggak perlu menekan Restart, jadi agent tidak terbuka dua kali. Pane yang tertinggal setelah banyak output juga disambungkan ulang, bukan diputus.
- Telegram: teks ponsel sekarang mengikuti pane terakhir hanya selama agent masih berjalan di sana. Jadi balasan ke kartu dari bot itu sendiri (baris pertama tanpa nama pane) nggak nyasar ke shell yang sudah menggantikan pane tadi; penolakan shell juga sekarang menyebut nama pane.
- Perbaikan: pane Claude tidak lagi terus menampilkan "butuh izin" setelah dialognya hilang; klik kedua "Buka dan kirim" tidak lagi membuka pane tambahan.
- Pane Claude yang file sesinya terbaca idle sekarang tidak lagi terus "butuh izin" saat prompt hook berasal dari agent latar.
- Pengaturan: Esc menutup formulir tambah akun tanpa ikut menutup Pengaturan; formulir tetap tertutup sampai lu menekan "+ Tambah akun".
- Pengaturan kembali menutupi seluruh jendela: garis ubah ukuran sidebar tidak lagi menembusnya, dan panel penggunaan meredup di belakang.
- Lonceng sekarang kosong setelah app dibuka: pane yang selesai saat Gembala tertutup tidak lagi membuat entri lonceng atau banner, dan pane yang tampil di jendela depan tidak menambah badge.
- Oh My Pi langsung jalan di mode auto (`--approval-mode=yolo`), baik dari profilnya maupun waktu diketik di pane zsh; profil yang nulis `permission = "default"` tetap nanya.

## 0.1.8

- Safety fix for Telegram permission buttons: Claude Code 2.1.311 asks with 4 options in a Bash dialog, and button "3" used to switch the session to auto mode. Buttons now come from the options on screen with their own words ("4. No"); options that change the permission mode never get a button, and an unknown dialog only gets Esc.
- First start asks "Do you usually use a terminal?" and picks Simple or Full mode (Settings › General). Simple uses everyday words and folds technical details.
- "+ Ask an agent" (⌘N) at the top of the sidebar. The welcome card opens each agent you have, or helps install one (types the install command into a new terminal tab for you to run).
- A sentence typed into the terminal by mistake ("command not found") offers to send it to an agent instead.
- The Ask an agent dialog starts with "I steer" for new users and shows agents by name.
- Approval cards in a pane stack instead of covering each other; the message drawer can answer "open an agent" requests too.

## 0.1.7

- Agents can close the helper panes they opened (`gembala close <pane>`), and a helper that sits idle 15 minutes after its reply closes by itself (Settings › General). Fewer idle agents eating RAM.
- Harness: a run that finishes closes its stage panes; a stopped or failed run keeps them, with a "Close stage panes" button.
- The Telegram command menu follows the installed version (`/to <pane> <text>` sends straight to a pane).
- Codex in auto mode uses its own reviewer (`--approve-for-me`) instead of never asking.
- Codex 0.167 and Oh My Pi 18.18 are marked tested; New task reminds you that a new folder asks for trust first.

## 0.1.6

- Codex panes get a status line like Claude's (model, context, 5-hour and weekly limits as bars).
- Telegram: permission buttons for Codex, the question shows on Claude's permission card, `/exit` says the agent left, a folder-trust dialog shows as "needs you".
- Tabs whose panes are gone close properly; Harness fixes (Codex stages, folder trust, fallback models).
