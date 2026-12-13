"""A kraft-paper CLI parcel for the download page."""
import sys
from pathlib import Path
from studio import box, camera, material, node, oval, point_at, render, rod, tube

kraft = material("Box", "da9958", .62)
top = material("Lid", "f0b976", .59)
seal = material("Wax", "e64629", .27, .13, .32)
red = material("Ribbon", "f35334", .32, .03,.2)
edge = material("Edge", "ad301c", .39)
teal = material("Stamp", "129aab", .38)
ivory = material("Letter", "fff7d9", .71)
paper = material("Label", "fffdf9", .65)
ink = material("Ink", "193549", .65)
gold = material("Star", "ffc049", .34, .27,.3)

package=node("Delivery")
package.rotation_euler = (-.08,.12,.19)
box(package,(0,0,-.153),(2.44,1.93,1.5),kraft,.114)
box(package,(0,0,.653),(2.5,2,.396),top,.077)
for pos,size in [
    ((0,0,.854),(.386,1.972,.038)),((0,0,.858),(2.462,.32,.04)),
]:
    box(package,pos,size,red,.018)
for side in (-1,1):
    for pos,size in [
      ((0,side*.965,-.217),(.375,.035,1.364)),((side*1.22,0,-.217),(.034,.32,1.364)),
      ((0,side*1.002,.654),(.387,.043,.389)),((side*1.252,0,.653),(.04,.319,.392))
    ]:
        box(package,pos,size,red,.017)
    for i in (-1,1):
        box(package,(i*.148,side*.984,-.217),(.014,.004,1.335),seal,.002)
    tube(package,[(0,0,.938),(.38*side,.045,1.264),(.64*side,.11,1.327),
                  (.736*side,.076,1.116),(.544*side,.018,.994),(0,0,.942)],.078,red)
    tube(package,[(0,0,.958),(.32*side,-.328,.918),(.46*side,-.6,.956),(.68*side,-.82,.886)],.057,seal)
    for k in range(2):
        rod(package,(-1.228,side*(.43+.139*k),-.364),(-1.228,side*(.43+.139*k),.054),.02,ink)
        for j in (-1,1):
            rod(package,(-1.228,side*(.43+.139*k),.054),(-1.228,side*(.43+.139*k)+j*.048,-.035),.019,ink)
    rod(package,(-1.228,side*.333,-.417),(-1.228,side*.666,-.417),.018,ink)
oval(package,(0,0,1.027),(.187,.161,.16),seal)
# A paper label, perforated stamp and a tiny bar code.
tag=node("Label",package,(-.669,-.984,-.18))
tag.rotation_euler.y=.153
box(tag,(0,0,0),(.72,.02,.72),paper,.012)
for i in range(6):
    box(tag,(-.3+.12*i,-.013,.301),(.085,.01,.057),seal if i%2 else ink,.003,(0,.29,0))
for i in range(3):
    box(tag,(-.109+i*.028,-.016,.14-i*.082),(.336+i*.055,.008,.024),ink,.002)
for i in range(20):
    box(tag,(-.291+i*.03,-.016,-.201),(.008+.013*(i%3==0),.006,.124),ink,.001)
post=node("Stamp",package,(.693,-.993,-.154))
post.rotation_euler.y=-.23
box(post,(0,0,0),(.63,.036,.726),ivory,.012)
box(post,(0,-.021,0),(.516,.016,.613),teal,.004)
oval(post,(0,-.032,0),(.194,.014,.194),paper)
for a,b in [((-.07,-.052,.101),(-.07,-.052,-.079)),((-.07,-.052,-.079),(.092,-.052,-.079))]:
    rod(post,a,b,.034,seal,.009)
# A letter is on its way.
letter=node("Envelope",None,(1.32,-.334,1.402))
letter.rotation_euler=(-.5,-.35,-.3)
box(letter,(0,0,0),(1.17,.08,.834),paper,.038)
for side in (-1,1):
    rod(letter,(side*.55,-.042,-.377),(side*.09,-.042,.002),.016,top)
    rod(letter,(side*.575,-.042,.393),(0,-.042,-.098),.02,top)
rod(letter,(0,-.036,-.104),(0,-.111,-.104),.124,seal,.016,48)
oval(letter,(0,-.107,-.104),(.083,.012,.083),red)
for x,y,z,r in [(1.74,0,.57,.082),(-1.63,.32,.953,.117),(.419,-.557,1.844,.062)]:
    oval(None,(x,y,z),(r,r,r),gold)
point_at(camera,(-4.37,-7.72,4.14),(0,0,.391),-.097)
camera.data.lens=64
render(Path(sys.argv[1])/"parcel.png",1200,952,40)
