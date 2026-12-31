# Web preview tabs

A tab can show an HTML file of the workspace or a web address. It uses the browser component that comes with the system: WebView2 on Windows and WKWebView on macOS. Alera ships no browser of its own. This page describes Classic, the Host and the shared code.

## How to open one

- **Open Preview** in the editor of an `.html` or `.htm` file. **Open Source** in the preview leads back to the editor. The preview shows the saved file and loads again after a file it uses was saved. A web page that was reached from it does not load again, so nothing typed there is lost.
- **New Web Preview** in the menu of the button for a new tab takes a web address or the path of an HTML file in the workspace. An address without a scheme gets `https`, and `http` for this computer.
- A web link in a terminal or a Markdown preview offers **Preview in Alera** and **Open in Default Browser** on a right click. The normal click stays as it was. In a terminal whose program reads the mouse, hold Shift. A web link in a chat with a Bot or in the group chat shows the same choice on a click. That includes an address in a message of your own. A phone opens it in its browser, and the web client in a new tab. An address in a chat begins with `http://` or `https://`, also right after Chinese words, and ends at a space, Chinese words or full-width punctuation. When the words of a link differ from where it leads, the target is shown behind them.

The bar above the page has back, forward, reload, the address, the source of a file and the default browser. A new address typed there is stored in the tab. Following a link is not: after a restart the tab begins at its stored address. While Alera runs, a tab that was hidden comes back at the last address, but without its history, its scroll position and what was typed into the page, because the browser is closed while nobody can see it.

## What is stored

The kind of the tab is `webPreview` and its payload is `{"source": "file" | "url", "value": "..."}`. A file is a path relative to the workspace with `/` between its parts. The Host refuses a target that is not allowed (`rust/alera-core/src/web_preview.rs`), and the app checks again when it reads one, because an older Host stores a tab without looking at it. Phones show the name of the tab and say to view it on the computer. The web client lists only terminals. An app without this feature keeps the tab.

## What a page may do

A page is not trusted.

- It has no way to call Alera or the Host.
- It runs scripts and may connect to any address. **Be careful with projects you do not trust: a page can send every file it can read to somebody else.** A page at the top of a workspace can read all of it apart from hidden files.
- Only `http`, `https` and files of the workspace load. Files are not read through `file://` but are handed out one by one after links were followed, so nothing outside the workspace is reachable.
- A page reads every file in the folder of the previewed HTML file and in the folders below it. From the rest of the workspace it gets only styles, scripts, pictures, fonts, sound and video, so a link to an HTML file outside that folder does not open. A link that ends in `.html` but leads to another kind of file is neither shown nor given to the default browser, which could start it as a program.
- Hidden files such as `.env` and everything in `.git` are refused, unless the previewed file is in that hidden folder itself.
- Downloads and requests for the camera, the microphone or the location are refused. A link that asks for a new window opens in the same tab, and only after a click.
- Cookies and other browsing data are apart from the browser of the user. On Windows they are in `web_preview` in the data folder of Alera, on macOS in the WebKit data of the app.

On Windows the app does not decide about each navigation, because the package would send a submitted form again without its content. WebView2 itself opens no local file from a page and asks before it starts another program.

## Where it does not work

- **Linux**: the package needs WebKitGTK at start, so Alera would not start on a system without it. The tab says so and offers the default browser.
- **Windows without the WebView2 Runtime**: the tab names what is missing and offers the default browser. Windows 11 includes the runtime.
- **A tab in a window of its own on Windows**: the package ties the page to the main window. The page is drawn and takes the mouse, but the keyboard and lists that open may not work there.
- While the page has the keyboard, shortcuts of Alera do not reach it. A click on the bar or a tab gives the keyboard back.

## Packages

`webview_all_windows` (MIT), `webview_all_wkwebview` and `webview_platform_interface` (both BSD) are pinned to 1.5.2 of 2026-11-19. They are used directly instead of through `webview_all`, which would make WebKitGTK a requirement on Linux. Only take a version that was published at least 30 days ago, for these packages and for everything they bring in, and compare its source with the version before. When the packages are updated, check again that forms, downloads, new windows and files behave as described here.

The first Windows build needs a network connection. The build script of `webview_all_windows` downloads `nuget.exe` 5.10.0 from nuget.org and checks its SHA-256, unless a `nuget` is on `PATH`, which it uses unchecked. That program fetches `Microsoft.Web.WebView2` 1.0.3650.58 (2025-12-08, the loader and headers, not a browser) and `Microsoft.Windows.ImplementationLibrary` 1.0.220914.1 (2022-09-15). Both versions are fixed, but the script does not check their hashes itself. The macOS package downloads nothing.

Version 1.5.2 has two faults on Windows that later versions fix, and `system_web_preview_browser.dart` works around them. The package frees the picture of a page while the drawing thread may still read it, so a page is taken out of the window first and closed 250 ms later. It also crashes when the engine ends while a page is open, so all pages are closed before the window is destroyed. Keep both until the package is updated.
