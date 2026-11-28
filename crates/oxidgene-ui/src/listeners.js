// The wheel turns over one element, sent to Rust as they happen without the
// engine waiting for an answer (`forward_wheel`, docs/ui-common.md §6.5).
// Run as the body of an async function, given `id` (the element's id) and
// `prevent` (whether a turn must not also scroll whatever holds the
// element). It never ends: the listener lives as long as the task reading it.
const element = document.getElementById(id);
if (element) {
    element.addEventListener("wheel", event => {
        if (prevent) event.preventDefault();
        dioxus.send([event.deltaMode, event.deltaY, event.clientX, event.clientY]);
    }, { passive: !prevent });
}
await new Promise(() => {});
