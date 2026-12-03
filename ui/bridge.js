(function () {
  if (typeof window.cefQuery !== "function" || window.inertial) return;
  const listeners = new Map();
  window.inertial = {
    send(msg) {
      return new Promise((resolve, reject) => {
        window.cefQuery({
          request: JSON.stringify(msg),
          onSuccess: (text) => resolve(text ? JSON.parse(text) : null),
          onFailure: (code, message) => reject(new Error(message || String(code)))
        });
      }).catch((error) => {
        console.warn("inertial", msg && msg.cmd, error.message);
        return null;
      });
    },
    on(event, handler) {
      if (typeof handler !== "function") return () => {};
      if (!listeners.has(event)) listeners.set(event, new Set());
      listeners.get(event).add(handler);
      return () => listeners.get(event).delete(handler);
    }
  };
  window.__inertialEmit = (event, data) => {
    for (const handler of listeners.get(event) || []) {
      try {
        handler(data);
      } catch (error) {
        console.error(error);
      }
    }
  };
  window.inertial.on("focusUrl", () => document.getElementById("url-bar-btn")?.click());
})();
