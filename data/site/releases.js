"use strict";

// Fills the table on releases.html from `releases.json`, which the publishing tools rewrite after
// every push and installer. A field an entry cannot know (an installer recovered from its folder
// has no manifest, and a version whose predecessor's manifest was not archived has no update size)
// shows as a dash.
(function () {
  var REPO = "https://github.com/thurn/vellum";
  var table = document.getElementById("releases");
  var status = document.getElementById("releases-status");
  var PLATFORMS = { "macos-arm64": "macOS", "linux-x64": "Linux", "windows-x64": "Windows" };

  function cell(row, content) {
    var td = document.createElement("td");
    if (content instanceof Node) {
      td.appendChild(content);
    } else {
      td.textContent = content === null || content === undefined ? "—" : String(content);
    }
    row.appendChild(td);
    return td;
  }

  function link(href, text) {
    var a = document.createElement("a");
    a.href = href;
    a.textContent = text;
    return a;
  }

  function megabytes(bytes) {
    return bytes === null || bytes === undefined ? null : (bytes / 1e6).toFixed(1) + " MB";
  }

  function built(iso) {
    if (!iso) {
      return null;
    }
    var time = document.createElement("time");
    time.dateTime = iso;
    time.title = iso;
    time.textContent = new Date(iso).toLocaleString(undefined, {
      dateStyle: "medium",
      timeStyle: "short",
    });
    return time;
  }

  function commit(sha) {
    var code = document.createElement("code");
    code.textContent = sha.slice(0, 12);
    var a = document.createElement("a");
    a.href = REPO + "/commit/" + sha;
    a.appendChild(code);
    return a;
  }

  fetch("releases.json", { cache: "no-cache" })
    .then(function (response) {
      if (!response.ok) {
        throw new Error("HTTP " + response.status);
      }
      return response.json();
    })
    .then(function (data) {
      var releases = (data && data.releases) || [];
      if (releases.length === 0) {
        status.textContent = "Nothing has been published yet.";
        return;
      }
      var body = table.tBodies[0];
      releases.forEach(function (r) {
        var row = body.insertRow();
        cell(row, r.serial);
        cell(row, PLATFORMS[r.platform] || r.platform);
        cell(row, r.kind === "installer" ? "Installer" : "Update");
        cell(row, built(r.built_at));
        cell(row, commit(r.commit));
        cell(row, r.interface ? r.interface.join(".") : null);
        cell(row, r.save_format);
        cell(row, megabytes(r.download));
        cell(
          row,
          r.installer
            ? link(
                r.installer.replace(/^\/+/, ""),
                "Disk image" + (r.installer_size ? " (" + megabytes(r.installer_size) + ")" : ""),
              )
            : null,
        );
      });
      table.hidden = false;
      status.textContent = "";
    })
    .catch(function (error) {
      status.textContent = "The release list could not be loaded (" + error.message + ").";
    });
})();
