# Raqeebah: An Open Source Logs Monitoring Platform
Raqeebah is a self-hosted platform made for the collective monitoring and management of your application logs, scheduled job logs, crash logs, etc. in a structured manner. It provides one centralized dashboard to view and structure live broadcasts of data from all across your services.
### Data Collection Points
1.  **Raqeebah CLI:** Any of the following commands will initiate a background process which broadcasts to Raqeebah:
    ```bash
    raqeebah run [project name] [process name] python app.py
    raqeebah run [project name] [process name] node index.js
    raqeebah run [project name] [process name] ./process.sh
    raqeebah run [project name] [process name] process.exe
    ```
2. **Raqeebah SDK:** Using the SDKs (Rust, Python, or Node.js) in your code, you can set up trackers for specified functions, which will track its initiation, execution, and success/failure.
3. **Raqeebah file change tracking:** Running this command initiates a background process which tracks any changes to the provided file (Text-based formats only) and reports them to Raqeebah:
    ```bash
    raqeebah watch [project name] [process name] file.txt
    ```
4. **Raqeebah logging hooks:** Using the SDKs, you can attach Raqeebah to your existing logging setup (Python's `logging`, Node's `winston`/`pino`, etc.) once at startup. After that, every log call made through that logger is automatically captured and tagged with its source.

### What Raqeebah Currently Does Not Track:
1. Remote file changes
2. Changes over the network
3. Async/Buffered logging may sometimes delay in appearance, but won't be lost.
### How It Works
Raqeebah's data transmission works via regular HTTP POST requests. The data transmission is authenticated via API keys, HMAC signing, and expiry windows, where each service has its own API key. And all four of the transmission methods use the same protocol to transmit textual data over to the central Raqeebah server. The configuration of the server location, etc., can be done via the `raqeebah init` command or by using the SDKs.
On the user end, there's a dashboard for creating projects, adding users, setting permissions, viewing different transmissions in comparison mode, advanced search, similarity search, and more.
### Getting Started
1. Download the raqeebah CLI on your server, and run `raqeebah init server`.
2. Access the live dashboard at the provided IP to set up your projects, users, generate API keys, etc.
3. At places of data sending, set up raqeebah processes using the example commands above or the SDKs depending on your setup, and start monitoring on your dashboard. The dashboard is realtime: it holds an authenticated event stream open, so new events, runs and services appear as they arrive.
For detailed documentation, visit https://raqeebah.syedsannan.com. Have suggestions? Use the Issues section of the repository, or contact me using the form on the website.

This project is licensed under the MIT license as included in the LICENSE file.
