# Code Completion

Flower starts a local language server on demand for supported languages. Press
`Ctrl+Space` or `F4` to request suggestions; some languages also show them
automatically while typing. Use `Up` / `Down` to choose, `Tab` to insert, and
`Esc` to dismiss. `Enter` accepts a manually requested suggestion.

Language servers run locally; Flower does not send source text to a cloud
completion service. The first request may take longer while a server starts or
indexes a project. Flower runs one server at a time and reuses it for files in
the same project and server family.

## Setup by language

| Language | Requirements |
| --- | --- |
| Rust | Install the Rust Analyzer and standard-library components with `rustup component add rust-analyzer rust-src`. Open a Rust file inside a Cargo project for language-server completions. |
| JavaScript and TypeScript | Install [Node.js](https://nodejs.org/) and run `npm install -g typescript@5 typescript-language-server`. A project TypeScript installation is preferred when it includes `tsserver.js`; Flower selects the nearest `tsconfig.json` or `jsconfig.json`, with `package.json` as a fallback. |
| Python | Run `npm install -g pyright`. Flower recognizes common Python project markers and uses a root `.venv` or `venv` when available. |
| C and C++ | Install [clangd](https://clangd.llvm.org/installation) on `PATH`. Provide `compile_commands.json` or `compile_flags.txt` for project-specific flags. Header files use the C++ language ID. |
| Java | Install [Eclipse JDT Language Server](https://github.com/eclipse-jdtls/eclipse.jdt.ls) and set `JDTLS_HOME` to its extracted directory. Set `JAVA_HOME` to a compatible JDK. Flower recognizes Maven and Gradle projects. |
| C# | Install a compatible [.NET SDK](https://dotnet.microsoft.com/download), then run `dotnet tool install -g csharp-ls`. For .NET 10, use `dotnet tool install -g csharp-ls --version 0.21.0`. Open a file inside a `.sln`, `.slnx`, or `.csproj` project. |

Rust `if`, `for`, and `const` templates work without a language server.
JavaScript and TypeScript also have `if`, `for`, and `const` templates that do
not require Node.js. Basic indentation after block openers is available without
a language server in the supported languages.

Completion is available for files up to 1 MiB. To keep Rust analysis
lightweight, Flower disables build-script analysis, procedural macros, and
check-on-save for the current session; suggestions that depend on generated
code may be incomplete.
