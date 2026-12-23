// The page works without this file. It adds the menu on small screens, the mark for the current
// section, and the copy buttons.
document.documentElement.classList.add("js");

const nav = document.querySelector(".nav");
const toggle = nav.querySelector(".nav-toggle");
const small = matchMedia("(max-width: 700px)");

function setMenu(open) {
  nav.classList.toggle("open", open);
  toggle.setAttribute("aria-expanded", String(open));
}
function fitMenu() {
  toggle.hidden = !small.matches;
  setMenu(false);
}
fitMenu();
small.addEventListener("change", fitMenu);
toggle.addEventListener("click", () => setMenu(!nav.classList.contains("open")));
nav.querySelector("nav").addEventListener("click", (event) => {
  if (event.target.closest("a")) setMenu(false);
});
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && nav.classList.contains("open")) {
    setMenu(false);
    toggle.focus();
  }
});

// A section is current while it crosses a line in the upper part of the window.
const links = new Map(
  [...nav.querySelectorAll('nav a[href^="#"]')].map((link) => [link.hash.slice(1), link]),
);
const observer = new IntersectionObserver(
  (entries) => {
    for (const { target, isIntersecting } of entries) {
      const link = links.get(target.id);
      if (isIntersecting) link.setAttribute("aria-current", "true");
      else link.removeAttribute("aria-current");
    }
  },
  { rootMargin: "-35% 0px -64% 0px" },
);
for (const id of links.keys()) observer.observe(document.getElementById(id));

// Copying needs a secure page: https or localhost.
if (navigator.clipboard) {
  for (const block of document.querySelectorAll(".steps pre")) {
    const box = document.createElement("div");
    box.className = "code";
    block.replaceWith(box);
    const button = document.createElement("button");
    button.type = "button";
    button.className = "copy";
    button.textContent = "Copy";
    button.setAttribute("aria-live", "polite");
    button.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(block.textContent);
        button.textContent = "Copied";
      } catch {
        button.textContent = "Not copied";
      }
      setTimeout(() => (button.textContent = "Copy"), 2000);
    });
    box.append(block, button);
  }
}

// The demonstration of Winux AI goes from task to task while it is seen. Choosing a task stops that, and so
// does the button. Without motion, the tasks are only chosen by hand.
const demo = document.querySelector(".demo");
const pause = demo.querySelector(".demo-pause");
const tasks = [...demo.querySelectorAll('input[name="task"]')];
const still = matchMedia("(prefers-reduced-motion: reduce)");
let playing = !still.matches;
let seen = false;
let timer;

function play() {
  clearTimeout(timer);
  pause.textContent = playing ? "Pause" : "Play";
  if (!playing || !seen) return;
  timer = setTimeout(() => {
    const next = (tasks.findIndex((task) => task.checked) + 1) % tasks.length;
    tasks[next].checked = true;
    play();
  }, 9000);
}
pause.hidden = still.matches;
pause.addEventListener("click", () => {
  playing = !playing;
  demo.classList.toggle("paused", !playing);
  play();
});
for (const task of tasks) {
  task.addEventListener("change", () => {
    playing = false;
    // The chosen task still plays once.
    demo.classList.remove("paused");
    play();
  });
}
new IntersectionObserver(([entry]) => {
  seen = entry.isIntersecting;
  play();
}, { threshold: 0.3 }).observe(demo);
