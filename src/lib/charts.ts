import { CustomChart, LineChart, ScatterChart, PieChart } from "echarts/charts";
import {
  DatasetComponent,
  DataZoomComponent,
  GridComponent,
  LegendComponent,
  MarkLineComponent,
  MarkPointComponent,
  TitleComponent,
  ToolboxComponent,
  TooltipComponent
} from "echarts/components";
import * as echarts from "echarts/core";
import { LabelLayout } from "echarts/features";
import { SVGRenderer } from "echarts/renderers";

echarts.use([
  TitleComponent,
  TooltipComponent,
  DataZoomComponent,
  GridComponent,
  ToolboxComponent,
  DatasetComponent,
  LegendComponent,
  MarkLineComponent,
  MarkPointComponent,
  CustomChart,
  SVGRenderer,
  LineChart,
  ScatterChart,
  PieChart,
  LabelLayout
]);

export type EChartsOptions = echarts.EChartsCoreOption;
export type EChartsTheme = string | object;
export type EChartsRenderer = "canvas" | "svg";
export type ChartOptions = {
  theme?: EChartsTheme;
  renderer?: EChartsRenderer;
  options: EChartsOptions;
};

const DEFAULT_OPTIONS: Partial<ChartOptions> = {
  theme: undefined,
  renderer: "svg"
};

export function chartable(element: HTMLElement, options: EChartsOptions) {
  const { theme, renderer } = {
    ...DEFAULT_OPTIONS
  };
  echarts.getInstanceByDom(element)?.dispose();
  const echartsInstance = echarts.init(element, theme, { renderer });
  echartsInstance.setOption(options, { notMerge: true });
  function handleResize() {
    echartsInstance.resize();
  }
  window.addEventListener("resize", handleResize);
  return {
    echartsInstance,
    destroy() {
      echartsInstance.dispose();
      window.removeEventListener("resize", handleResize);
    },
    update(newOptions: EChartsOptions) {
      echartsInstance.setOption({
        ...newOptions
      });
    }
  };
}

export const chartTooltipTheme = {
  confine: true,
  backgroundColor: "#27272a",
  borderColor: "#52525b",
  textStyle: { color: "#fafafa", fontSize: 13 }
};

export const defaultOptions: EChartsOptions = {
  textStyle: {
    fontFamily: "Inter Variable"
  },
  grid: {
    left: "2%",
    right: "5%",
    bottom: 70,
    top: "15%",
    outerBoundsMode: "same",
    outerBoundsContain: "axisLabel"
  },
  tooltip: {
    trigger: "axis"
  },
  toolbox: {
    feature: {
      restore: {}
    }
  },
  dataZoom: [
    {
      type: "inside",
      throttle: 50
    },
    {
      type: "slider",
      fillerColor: "rgba(80,80,80,.5)",
      borderColor: "rgba(80,80,80,.5)",
      handleStyle: {
        color: "rgba(80,80,80,.5)"
      },
      moveHandleStyle: {
        color: "rgba(136,136,136)"
      }
    }
  ]
};
