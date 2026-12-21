# Third-party notices

## Freefall

`src/freefall/` re-implements the user interface of the Freefall macOS app
(menu-bar popover, companion overlay, Settings, History, onboarding, consent
window; source: https://github.com/walidboulanouar/freefall, `app/Sources`) for
Windows and talks to its Python brain. No Apple or Freefall assets are copied:
icons are Segoe Fluent Icons or drawn in code, and the app icon is read from the
installed app at runtime.

```
MIT License

Copyright (c) 2026 Freefall contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Swift libraries

`assets/swift` contains the unmodified x86_64 parts, and `assets/swift/arm64` the unmodified arm64 parts, of these libraries of the Swift project
(https://www.swift.org), Copyright (c) Apple Inc. and the Swift project authors:

- from the Swift 5.10.1 toolchain for macOS: `libswiftCore`, `libswift_Concurrency`,
  `libswift_StringProcessing`, `libswift_RegexParser`, `libswiftRegexBuilder`,
  `libswiftObservation`, `libswiftDistributed`
- from the Swift 5.3.3 toolchain for macOS: `libswiftFoundation`, `libswiftCoreFoundation`,
  `libswiftCoreGraphics`, `libswiftDarwin`, `libswiftDispatch`, `libswiftObjectiveC`

Licensed under the Apache License 2.0 with Runtime Library Exception, see `assets/swift/LICENSE.txt`.

All other Swift libraries there (`SwiftUI`, `Combine`, `SwiftData`, `FoundationNew`, `Network` …)
are Machdock's own code (`swiftui/`); they contain nothing from Apple's frameworks of the same name.

## LLVM libc++, libc++abi, libunwind

`assets/swift/libc++.1.dylib.gz` is built from the LLVM sources that come with Zig 0.17.1
(`runtime/cxx/build.sh`). Licensed under the Apache License 2.0 with LLVM Exceptions, see
`assets/swift/LICENSE-LLVM.txt`.

## nekodrop

Machdock.exe carries the unmodified installer of nekodrop 3.5.8 (`assets/nekodrop`), Copyright (c) the nekodrop
project, licensed under the GNU General Public License version 2 (`LICENSE-nekodrop.txt`). It is a separate
program that Machdock only installs and removes at the user's request. Source code:
https://github.com/zheznanohana/nekodrop/tree/v3.5.8
