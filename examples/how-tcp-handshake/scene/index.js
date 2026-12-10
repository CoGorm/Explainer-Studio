// Composes the chapters. Order here does not matter: the runtime matches
// chapter modules to timeline chapters by id.
import { defineScene } from "xp:runtime/v1";
import shared from "./shared.js";
import why from "./ch-why.js";
import handshake from "./ch-handshake.js";
import whyThree from "./ch-why-three.js";
import teardown from "./ch-teardown.js";

export default defineScene({ shared, chapters: [why, handshake, whyThree, teardown] });
