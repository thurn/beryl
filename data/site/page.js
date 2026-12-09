"use strict";

// Shows a platform's download button only once its `latest.json` names an installer, so a
// platform that has no published release (Windows, until its signing is set up) has no button
// that leads to a missing file. Without JavaScript every button stays visible and links to its
// `latest.json`, as the noscript note says.
(function () {
  var links = document.querySelectorAll("a[data-platform]");
  var status = document.getElementById("download-status");
  var pending = links.length;
  var shown = 0;

  function settle() {
    pending -= 1;
    if (pending === 0 && shown === 0 && status) {
      status.textContent = "No downloads are available yet.";
    }
  }

  links.forEach(function (link) {
    var platform = link.getAttribute("data-platform");
    link.hidden = true;
    if (!platform) {
      settle();
      return;
    }
    fetch("installers/" + platform + "/latest.json", { cache: "no-cache" })
      .then(function (response) {
        if (!response.ok) {
          throw new Error("HTTP " + response.status);
        }
        return response.json();
      })
      .then(function (data) {
        if (data && typeof data.installer === "string" && data.installer.length > 0) {
          link.setAttribute("href", data.installer.replace(/^\/+/, ""));
          link.hidden = false;
          shown += 1;
        }
      })
      .catch(function () {})
      .then(settle);
  });
})();
