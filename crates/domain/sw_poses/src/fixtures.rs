//! A made-up arm for the tests of what uses pose sets.

/// The path of the arm in a project.
pub const ARM: &str = "files/models/crane/crane.urdf";

/// A made-up arm: `shoulder` turns about Z up to 90 degrees, `lift` slides 0 to 0.4 m along Z, `elbow` turns about Z without an
/// end, 1 m ahead of the shoulder, `hand` lies 0.5 m ahead of the elbow. `finger` follows the elbow.
pub const ARM_FILE: &str = r#"<robot name="crane">
  <link name="foot"/><link name="upper"/><link name="mast"/><link name="lower"/><link name="hand"/><link name="finger"/>
  <joint name="shoulder" type="revolute">
    <parent link="foot"/><child link="upper"/><axis xyz="0 0 1"/>
    <limit lower="-1.5707963267948966" upper="1.5707963267948966" effort="10" velocity="2"/>
  </joint>
  <joint name="lift" type="prismatic">
    <parent link="upper"/><child link="mast"/><axis xyz="0 0 1"/>
    <limit lower="0" upper="0.4" effort="10" velocity="2"/>
  </joint>
  <joint name="elbow" type="continuous">
    <parent link="mast"/><child link="lower"/><origin xyz="1 0 0"/><axis xyz="0 0 1"/>
  </joint>
  <joint name="wrist" type="fixed">
    <parent link="lower"/><child link="hand"/><origin xyz="0.5 0 0"/>
  </joint>
  <joint name="grip" type="continuous">
    <parent link="hand"/><child link="finger"/><axis xyz="0 0 1"/><mimic joint="elbow" multiplier="-1"/>
  </joint>
</robot>
"#;

/// A robot file with `joints` joints in a row, `j1` the first, each turning about Z without an end.
#[must_use]
pub fn chain(joints: u16) -> String {
    let part = |joint: u16| {
        let parent = joint - 1;
        format!(
            "<link name=\"p{joint}\"/><joint name=\"j{joint}\" type=\"continuous\"><parent link=\"p{parent}\"/><child link=\"p{joint}\"/>\
             <axis xyz=\"0 0 1\"/></joint>"
        )
    };
    let parts: String = (1..=joints).map(part).collect();
    format!("<robot name=\"chain\"><link name=\"p0\"/>{parts}</robot>")
}
