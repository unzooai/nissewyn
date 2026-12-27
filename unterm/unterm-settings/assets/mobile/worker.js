// Shows what the computer sent to this phone. It keeps nothing and answers no
// request: the page always comes from the computer.
self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (event) => event.waitUntil(self.clients.claim()));

self.addEventListener("push", (event) => {
  let said = {};
  try { said = event.data.json(); } catch (_) {}
  event.waitUntil(self.registration.showNotification(said.title || "", {
    body: said.body || "", tag: said.tag || "message", renotify: true, icon: "/app-icon.png",
  }));
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil((async () => {
    const open = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
    if (open.length) return open[0].focus();
    return self.clients.openWindow("/");
  })());
});
