# ChatGPT Shell

[简体中文](README-zh_CN.md)

**An unofficial macOS app for `chatgpt.com`, built as a personal learning project.** It is independently maintained and has no affiliation with or endorsement from OpenAI. It opens the live ChatGPT website in a native macOS window using Vitul and WebKit. No API key is required.

![ChatGPT home page in a native macOS window](docs/screenshots/chat.png)

## What the app adds

- A draggable native title bar that follows the website's appearance and dims behind web dialogs.
- A Page menu for Home (`⌘⇧H`), Back (`⌘[`), and Forward (`⌘]`). A home button appears on sign-in pages outside the main ChatGPT interface.
- A loading indicator for page navigation. External links open in your default browser, while supported sign-in redirects can continue in the app.

## Screenshots

| Images | Shopping |
| --- | --- |
| [![Images page](docs/screenshots/images.png)](docs/screenshots/images.png) | [![Shopping page](docs/screenshots/shopping.png)](docs/screenshots/shopping.png) |
| **Plugins** | **Settings** |
| [![Plugins page](docs/screenshots/plugins.png)](docs/screenshots/plugins.png) | [![Settings page](docs/screenshots/settings.png)](docs/screenshots/settings.png) |

## Install on Apple Silicon

Download `ChatGPT Shell.dmg`, open it, and drag `ChatGPT Shell.app` to `Applications`. The app uses the bundle identifier `net.djbird.chatgptshell`. [Latest release](https://github.com/djbird2046/chatgpt-shell/releases/latest)

## Build from source

Install Node.js with npm, the Rust toolchain, and Apple's Xcode Command Line Tools. From the repository root, run:

```sh
npm ci
npm run build
open "src-vitul/target/release/bundle/macos/ChatGPT Shell.app"
```

The build has been verified on Apple Silicon with macOS 27.2.1. Intel Macs and older macOS versions have yet to be verified. The build uses ad hoc signing for local use.

## Sign-in and microphone access

Sign-in happens on the live ChatGPT website and its supported identity providers. The app uses its own WebKit session. Dictation and voice can request macOS microphone access when you start them. Availability of web features and sign-in methods depends on the live website.

When reporting an issue, include your macOS version, Mac architecture, and steps to reproduce it. Remove account details and private chat content from screenshots and logs.

## License and branding

The project source is released under the [MIT License](LICENSE). Third-party dependencies retain their respective licenses. The ChatGPT name and logo belong to OpenAI. Use of those marks is subject to the [OpenAI Brand Guidelines](https://openai.com/brand/).

When using or distributing this project or a derivative, please avoid impersonating OpenAI, implying official authorization or endorsement, or using its name to mislead or defraud others. Users and distributors are responsible for their own conduct.
