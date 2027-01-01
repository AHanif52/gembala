import { mount } from "svelte";
import App from "./App.svelte";
import "./app.css";
import "./theme";

export default mount(App, { target: document.getElementById("app")! });
