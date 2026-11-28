// Whether the home page's create-tree card is in view without scrolling,
// kept as the `data-create-in-view` attribute of the page, which the
// toolbar's button reads to fold away (pages/home.rs). The attribute is set
// from what moves the card, not from the button: the button does not come and
// go as the page scrolls, and hiding it never moves the card down, so the two
// cannot alternate.
//
// Evaluated before each call; the object is built once per page.
window.oxidgeneHomeFold ??= (() => {
    let observer = null;

    // The distance of the card's bottom from the top of the page. Offsets, not
    // the bounding box: the cards' entrance animation shifts the box while
    // they fade in.
    const bottomOf = (page, target) => {
        let bottom = target.offsetHeight;
        for (let element = target; element && element !== page; element = element.offsetParent) {
            bottom += element.offsetTop;
        }
        return bottom;
    };

    return {
        // Starts watching the page now on screen, letting go of the page
        // before it. The observer also lets go once its page has left the
        // document.
        watch() {
            observer?.disconnect();
            observer = null;
            const page = document.querySelector(".home-page");
            const main = page?.querySelector(".home-main");
            if (!page || !main) return;
            const measure = () => {
                if (!page.isConnected) {
                    watching.disconnect();
                    return;
                }
                const target = page.querySelector("[data-create-tree]");
                const bottom = target ? bottomOf(page, target) : Infinity;
                page.toggleAttribute("data-create-in-view", bottom <= page.clientHeight);
            };
            const watching = new ResizeObserver(measure);
            watching.observe(page);
            watching.observe(main);
            observer = watching;
        },
    };
})();
