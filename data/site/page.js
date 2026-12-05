"use strict";

(function () {
  var links = document.querySelectorAll("a[data-platform]");
  var status = document.getElementById("download-status");

  links.forEach(function (link) {
    var platform = link.getAttribute("data-platform");
    if (!platform) {
      return;
    }
    var latestUrl = "installers/" + platform + "/latest.json";
    fetch(latestUrl, { cache: "no-cache" })
      .then(function (response) {
        if (!response.ok) {
          throw new Error("HTTP " + response.status);
        }
        return response.json();
      })
      .then(function (data) {
        if (data && typeof data.installer === "string" && data.installer.length > 0) {
          link.setAttribute("href", data.installer.replace(/^\/+/, ""));
        }
      })
      .catch(function () {
        if (status && !status.textContent) {
          status.textContent = "Installer metadata is not yet published for all platforms.";
        }
      });
  });
})();
