// The media viewer's stage: the picture fitted to the room it has, zoomed
// about a point and dragged when it overflows (components/media_stage.rs).
// Size and scroll move in one operation, so that Rust adopts a state already
// on screen and no intermediate displaced frame is drawn.
//
// Evaluated before each call; the object is built once per page.
window.oxidgeneStage ??= (() => {
    // How many frames to wait for the picture to decode before giving up.
    const DECODE_FRAMES = 8;
    const frame = () => new Promise(requestAnimationFrame);

    const imageOf = stage => stage?.querySelector(".media-viewer-image");

    // The room the picture has: the stage's inner size.
    const roomOf = stage => {
        const style = getComputedStyle(stage);
        return [
            stage.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight),
            stage.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom),
        ];
    };

    const size = (image, width, height) => {
        image.style.width = `${width}px`;
        image.style.height = `${height}px`;
        image.style.maxWidth = "none";
        image.style.maxHeight = "none";
    };

    return {
        // The picture's natural size and the stage's inner one, `[natural
        // width, natural height, room width, room height]`, once the picture
        // has decoded; null when there is none to measure.
        async measure(stageId, imageId) {
            const image = document.getElementById(imageId);
            const stage = document.getElementById(stageId);
            if (!image || !stage) return null;
            for (let waited = 0; waited < DECODE_FRAMES && (!image.complete || !image.naturalWidth); waited += 1) {
                await frame();
            }
            if (!image.naturalWidth || !image.naturalHeight) return null;
            return [image.naturalWidth, image.naturalHeight, ...roomOf(stage)];
        },

        // Fits the picture to the stage and answers its fitted `[width,
        // height]`.
        fit(stageId) {
            const stage = document.getElementById(stageId);
            const image = imageOf(stage);
            if (!stage || !image || !image.naturalWidth || !image.naturalHeight) return null;
            const [roomWidth, roomHeight] = roomOf(stage);
            const scale = Math.min(roomWidth / image.naturalWidth, roomHeight / image.naturalHeight);
            const width = image.naturalWidth * scale;
            const height = image.naturalHeight * scale;
            size(image, width, height);
            stage.classList.remove("is-zoomed", "is-overflow-x", "is-overflow-y");
            stage.scrollLeft = 0;
            stage.scrollTop = 0;
            return [width, height];
        },

        // Sizes the picture to `width` by `height` and scrolls in the same
        // operation, keeping the point under the pointer (`pointerX`,
        // `pointerY`, null for the centre) in place, or centring the picture
        // when `center`. Answers on which axes it overflows, `[x, y]`.
        zoom(stageId, { pointerX, pointerY, width, height, zoomed, center }) {
            const stage = document.getElementById(stageId);
            const image = imageOf(stage);
            if (!stage || !image) return null;
            const rect = stage.getBoundingClientRect();
            const before = image.getBoundingClientRect();
            const clientX = pointerX ?? before.left + before.width / 2;
            const clientY = pointerY ?? before.top + before.height / 2;
            const screenX = clientX - rect.left;
            const screenY = clientY - rect.top;
            // The point under the pointer, as a share of the picture.
            const shareX = Math.max(0, Math.min(1, (clientX - before.left) / before.width));
            const shareY = Math.max(0, Math.min(1, (clientY - before.top) / before.height));
            size(image, width, height);
            stage.classList.toggle("is-zoomed", zoomed);
            const [roomWidth, roomHeight] = roomOf(stage);
            const overflowX = width > roomWidth;
            const overflowY = height > roomHeight;
            stage.classList.toggle("is-overflow-x", overflowX);
            stage.classList.toggle("is-overflow-y", overflowY);
            if (center) {
                stage.scrollLeft = Math.max(0, (stage.scrollWidth - stage.clientWidth) / 2);
                stage.scrollTop = Math.max(0, (stage.scrollHeight - stage.clientHeight) / 2);
            } else {
                const after = image.getBoundingClientRect();
                const imageLeft = after.left - rect.left + stage.scrollLeft;
                const imageTop = after.top - rect.top + stage.scrollTop;
                stage.scrollLeft = imageLeft + shareX * after.width - screenX;
                stage.scrollTop = imageTop + shareY * after.height - screenY;
            }
            return [overflowX, overflowY];
        },

        // Scrolls the stage back by what the pointer moved, so the picture
        // follows the drag.
        drag(stageId, deltaX, deltaY) {
            const stage = document.getElementById(stageId);
            if (!stage) return;
            stage.scrollLeft -= deltaX;
            stage.scrollTop -= deltaY;
        },
    };
})();
