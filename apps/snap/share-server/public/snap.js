// The page of a shared file works without this: it adds "Copy link", "Report", and the exact hour in local time.
const $ = (id) => document.getElementById(id);
const say = (text) => ($("said").textContent = text);

const time = document.querySelector("time");
time.title = new Date(time.dateTime).toLocaleString(document.documentElement.lang, { dateStyle: "full", timeStyle: "short" });

const copy = $("copy");
copy.hidden = !navigator.clipboard;
copy.onclick = async () => {
  await navigator.clipboard.writeText(location.origin + location.pathname).then(() => say(copy.dataset.done), () => say(ask.dataset.failed));
};

const ask = $("ask");
$("report").hidden = false;
$("report").onclick = () => ask.showModal();
$("cancel").onclick = () => ask.close();
$("yes").onclick = async () => {
  ask.close();
  const r = await fetch(`/api/${ask.dataset.id}/report`, { method: "POST" }).catch(() => null);
  say(r?.ok ? ask.dataset.done : ask.dataset.failed);
  if (r?.ok) $("report").hidden = true;
};
