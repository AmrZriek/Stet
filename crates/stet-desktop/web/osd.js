(function () {
    "use strict";

    var api = window.__TAURI__ && window.__TAURI__.event;
    if (!api) {
      return;
    }

    var kinds = ["loading", "success", "warning", "info"];
    var card = document.getElementById("card");
    var message = document.getElementById("message");
    var sequence = 0;
    var hideTimer = null;

    function apply(payload) {
      if (!payload || typeof payload !== "object") {
        return;
      }
      var next = payload.seq;
      if (!Number.isSafeInteger(next) || next <= sequence) {
        return;
      }
      sequence = next;
      if (hideTimer !== null) {
        if (typeof clearTimeout === "function") {
          clearTimeout(hideTimer);
        }
        hideTimer = null;
      }

      var kind = kinds.indexOf(payload.kind) >= 0 ? payload.kind : "info";
      var text = typeof payload.message === "string" ? payload.message : "";

      // Never interpret the message as markup: textContent is the only sink.
      document.body.dataset.kind = kind;
      message.textContent = text;

      // Remove and re-add the animation classes so a replacement message restarts the
      // fade-in. The forced reflow makes the restart reliable.
      card.classList.remove("visible", "pulsing");
      void card.offsetWidth;
      card.classList.add("visible");
      if (kind === "loading") {
        card.classList.add("pulsing");
      } else if (typeof setTimeout === "function") {
        var duration = kind === "warning" ? 5060 : 3060;
        var expected = sequence;
        hideTimer = setTimeout(function () {
          hideTimer = null;
          if (sequence === expected) {
            card.classList.remove("visible", "pulsing");
          }
        }, duration);
      }
      api.emit("stet://osd-applied", sequence).catch(function () {});
    }

    api.listen("stet://osd", function (event) {
      apply(event && event.payload);
    }).then(function () {
      // The listener is registered; ask the host to replay the latest status.
      return api.emit("stet://osd-ready", {});
    }).catch(function () {
      // The native page-load replay is the fallback when emit is unavailable.
    });
  })();
